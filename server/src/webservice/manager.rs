//! Web 服务规则的增删改查、启停与状态汇总。
//!
//! 规则列表保存在内存的互斥锁中，每次修改的流程固定为：
//! 1. 校验并规范化设置（失败直接返回，不改动任何状态）；
//! 2. 写入 `webservice.toml`（失败则内存保持原样）；
//! 3. 停止旧监听、按新设置启动监听（启动失败只体现在该规则的 `status` / `error` 中，不影响其他规则）。
//!
//! 统计与访问日志属于规则本身，修改设置时保持不变，只有删除规则时才清除。

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

use super::error::WebServiceError;
use super::model::{RuleRecord, RuleSpec, RuleStatus, SubRuleSpec};
use super::runtime::{self, RuleContext, Running};
use super::stats::{AccessLog, LogBuffer, RuleStats, StatsView};
use super::store;
use crate::config::ConfigStore;

/// 返回给前端的规则视图：规则设置平铺在顶层，外加 id、运行状态与统计。
#[derive(Debug, Clone, Serialize)]
pub struct RuleView {
    /// 规则 id。
    pub id: String,
    /// 运行状态：监听中、已停用或启动失败。
    pub status: RuleStatus,
    /// 启动失败时的原因，面向用户；正常时为空串。
    pub error: String,
    /// 运行统计。
    pub stats: StatsView,
    /// 规则设置（平铺）。
    #[serde(flatten)]
    pub spec: RuleSpec,
}

/// 内存中的一条规则及其运行期状态。
struct Entry {
    /// 持久化的记录（id 与设置）。
    record: RuleRecord,
    /// 累计统计，跨设置修改保持不变。
    stats: Arc<RuleStats>,
    /// 访问日志，跨设置修改保持不变。
    logs: Arc<LogBuffer>,
    /// 正在运行的监听。`None` 表示未监听。
    running: Option<Running>,
    /// 运行状态。
    status: RuleStatus,
    /// 启动失败的原因。
    error: String,
}

impl Entry {
    /// 生成接口视图。
    fn view(&self) -> RuleView {
        RuleView {
            id: self.record.id.clone(),
            status: self.status,
            error: self.error.clone(),
            stats: self.stats.view(),
            spec: self.record.spec.clone(),
        }
    }
}

/// 内部可变状态：规则列表，顺序即界面顺序；另有分组名称列表（按添加顺序）。
struct Inner {
    /// 所有规则。
    entries: Vec<Entry>,
    /// 分组列表。子规则的分组只能取这里的名称，空串表示未分组。
    groups: Vec<String>,
}

/// 分组名最多字符数，超出时提示用户，避免界面与配置文件被异常长的名称撑坏。
const MAX_GROUP_NAME_CHARS: usize = 32;

/// Web 服务规则管理器，供 API 层共享。
pub struct WebServiceManager {
    /// `webservice.toml` 的存储位置。
    store: ConfigStore,
    /// 规则列表与运行状态。
    inner: Mutex<Inner>,
    /// 加载时的配置问题提示。
    warnings: Vec<String>,
}

impl WebServiceManager {
    /// 从配置文件加载规则。此时只加载配置，不启动监听；启动请调用 [`WebServiceManager::start_enabled`]。
    pub fn load(store: ConfigStore) -> Result<Self, WebServiceError> {
        let loaded = store::load(&store)?;
        let groups = store::load_groups(&store)?;
        let mut warnings = loaded.warnings;
        warnings.extend(groups.warnings);
        warnings.iter().for_each(|warning| tracing::warn!(%warning, "Web 服务配置存在问题"));
        // 规则里引用过、但分组列表中没有的名称（旧版本的自由文本分组）补进列表：
        // 这样界面可以看到并管理它们，删除或改名时也能同步到规则上。
        let mut known = groups.names;
        for record in &loaded.records {
            for name in referenced_groups(&record.spec) {
                if !known.contains(&name) {
                    known.push(name);
                }
            }
        }
        let entries = loaded
            .records
            .into_iter()
            .map(|record| Entry {
                record,
                stats: Arc::new(RuleStats::default()),
                logs: Arc::new(LogBuffer::default()),
                running: None,
                status: RuleStatus::Stopped,
                error: String::new(),
            })
            .collect();
        Ok(Self {
            store,
            inner: Mutex::new(Inner { entries, groups: known }),
            warnings,
        })
    }

    /// 加载时的配置提示，供界面展示；正常时为空。
    pub fn warnings(&self) -> Vec<String> {
        self.warnings.clone()
    }

    /// 分组列表，顺序与添加顺序一致。分组只是名称列表，保存在 `webservice.toml` 的 `groups` 段中。
    pub fn list_groups(&self) -> Vec<String> {
        self.lock().groups.clone()
    }

    /// 新增分组。名称去掉首尾空白后不能为空、不能超过 [`MAX_GROUP_NAME_CHARS`] 个字符，且不能与已有分组重名。
    pub fn create_group(&self, name: &str) -> Result<Vec<String>, WebServiceError> {
        let name = normalize_group_name(name)?;
        let mut inner = self.lock();
        if inner.groups.contains(&name) {
            return Err(WebServiceError::Invalid(format!("分组已存在: {name}")));
        }
        let mut groups = inner.groups.clone();
        groups.push(name);
        store::save_groups(&self.store, &groups)?;
        inner.groups = groups;
        Ok(inner.groups.clone())
    }

    /// 重命名分组，并把所有引用该分组的子规则与默认规则改为新名称。
    pub fn rename_group(&self, old: &str, new: &str) -> Result<Vec<String>, WebServiceError> {
        let mut inner = self.lock();
        let old = existing_group(&inner, old)?;
        let new = normalize_group_name(new)?;
        if old == new {
            return Ok(inner.groups.clone());
        }
        if inner.groups.contains(&new) {
            return Err(WebServiceError::Invalid(format!("分组已存在: {new}")));
        }
        let groups: Vec<String> = inner
            .groups
            .iter()
            .map(|group| if *group == old { new.clone() } else { group.clone() })
            .collect();
        self.persist_groups(&mut inner, groups, &old, &new)
    }

    /// 删除分组，并取消所有已关联该分组的子规则与默认规则的关联（改为未分组）。规则本身保留。
    pub fn remove_group(&self, name: &str) -> Result<Vec<String>, WebServiceError> {
        let mut inner = self.lock();
        let name = existing_group(&inner, name)?;
        let groups: Vec<String> = inner.groups.iter().filter(|group| **group != name).cloned().collect();
        self.persist_groups(&mut inner, groups, &name, "")
    }

    /// 把分组列表与规则中的引用一起落盘，成功后再更新内存状态。
    ///
    /// 先写规则、后写分组列表。如果第二步失败，下次加载时规则里引用的名称会自动补进分组列表，
    /// 因此不会留下引用了不存在分组的规则。`to` 为空串时表示取消关联（未分组）。
    fn persist_groups(
        &self,
        inner: &mut Inner,
        groups: Vec<String>,
        from: &str,
        to: &str,
    ) -> Result<Vec<String>, WebServiceError> {
        let mut records = records_of(inner);
        for record in records.iter_mut() {
            retarget_group(&mut record.spec, from, to);
        }
        store::save(&self.store, &records)?;
        store::save_groups(&self.store, &groups)?;
        for (entry, record) in inner.entries.iter_mut().zip(records) {
            entry.record = record;
        }
        inner.groups = groups;
        Ok(inner.groups.clone())
    }

    /// 按配置启动所有已启用的规则。单条失败只记录在该规则的错误信息里。
    pub fn start_enabled(&self) {
        let mut inner = self.lock();
        for entry in inner.entries.iter_mut() {
            apply(entry);
        }
        let total = inner.entries.len();
        let configured = inner.entries.iter().filter(|entry| entry.record.spec.enabled).count();
        let running = inner.entries.iter().filter(|entry| entry.running.is_some()).count();
        tracing::info!(rules = total, enabled = configured, running, "Web 服务配置已加载");
    }

    /// 全部规则的视图，顺序与界面一致。
    pub fn list(&self) -> Vec<RuleView> {
        self.lock().entries.iter().map(Entry::view).collect()
    }

    /// 新增规则。规则 id 与子规则 id 由管理器分配。
    pub fn create(&self, spec: RuleSpec) -> Result<RuleView, WebServiceError> {
        let mut inner = self.lock();
        let spec = prepare(spec, &inner.groups)?;
        let record = RuleRecord {
            id: new_id(),
            spec,
        };
        let mut records = records_of(&inner);
        records.push(record.clone());
        store::save(&self.store, &records)?;
        let mut entry = Entry {
            record,
            stats: Arc::new(RuleStats::default()),
            logs: Arc::new(LogBuffer::default()),
            running: None,
            status: RuleStatus::Stopped,
            error: String::new(),
        };
        apply(&mut entry);
        let view = entry.view();
        inner.entries.push(entry);
        Ok(view)
    }

    /// 修改规则设置。规则 id 保持不变；子规则沿用请求中的 id，空 id 时分配新 id。
    pub fn update(&self, id: &str, spec: RuleSpec) -> Result<RuleView, WebServiceError> {
        let mut inner = self.lock();
        let index = position(&inner, id)?;
        let spec = prepare(spec, &inner.groups)?;
        let mut records = records_of(&inner);
        records[index].spec = spec.clone();
        store::save(&self.store, &records)?;
        let entry = &mut inner.entries[index];
        entry.record.spec = spec;
        apply(entry);
        Ok(entry.view())
    }

    /// 删除规则：先停止监听，再从列表与配置文件中移除。统计与日志随之清除。
    pub fn remove(&self, id: &str) -> Result<(), WebServiceError> {
        let mut inner = self.lock();
        let index = position(&inner, id)?;
        let mut records = records_of(&inner);
        records.remove(index);
        store::save(&self.store, &records)?;
        // 移除 Entry 时其 Running 被丢弃，监听随之关闭。
        inner.entries.remove(index);
        Ok(())
    }

    /// 启用或停用规则。停用时释放端口，启用时重新监听。
    ///
    /// 开启时先尝试监听，只有监听成功才保存“开启”状态。失败时回滚为停止、不写入配置，
    /// 并返回 [`WebServiceError::StartFailed`]，使界面开关保持关闭，而不是停留在一个并未真正运行的“开启”状态。
    pub fn set_enabled(&self, id: &str, enabled: bool) -> Result<RuleView, WebServiceError> {
        let mut inner = self.lock();
        let index = position(&inner, id)?;
        let mut records = records_of(&inner);
        records[index].spec.enabled = enabled;
        let entry = &mut inner.entries[index];
        entry.record.spec.enabled = enabled;
        apply(entry);
        if enabled && entry.status == RuleStatus::Error {
            let reason = entry.error.clone();
            entry.record.spec.enabled = false;
            apply(entry);
            return Err(WebServiceError::StartFailed(reason));
        }
        if let Err(err) = store::save(&self.store, &records) {
            // 保存失败时回到修改前的状态，避免运行状态与配置文件不一致。
            entry.record.spec.enabled = !enabled;
            apply(entry);
            return Err(err.into());
        }
        Ok(entry.view())
    }

    /// 按给定顺序重排规则。`ids` 必须恰好包含全部规则 id，各只出现一次。
    pub fn reorder(&self, ids: &[String]) -> Result<Vec<RuleView>, WebServiceError> {
        let mut inner = self.lock();
        let mut sorted_given: Vec<&String> = ids.iter().collect();
        let mut sorted_current: Vec<&String> = inner.entries.iter().map(|entry| &entry.record.id).collect();
        sorted_given.sort();
        sorted_current.sort();
        if sorted_given != sorted_current {
            return Err(WebServiceError::Invalid("规则顺序必须包含且只包含全部规则各一次".to_string()));
        }
        let mut reordered = Vec::with_capacity(ids.len());
        for id in ids {
            let position = inner
                .entries
                .iter()
                .position(|entry| entry.record.id == *id)
                .ok_or_else(|| WebServiceError::NotFound(id.clone()))?;
            reordered.push(inner.entries.remove(position));
        }
        let records: Vec<RuleRecord> = reordered.iter().map(|entry| entry.record.clone()).collect();
        store::save(&self.store, &records)?;
        inner.entries = reordered;
        Ok(inner.entries.iter().map(Entry::view).collect())
    }

    /// 指定规则的访问日志，最新的在前。
    pub fn logs(&self, id: &str) -> Result<Vec<AccessLog>, WebServiceError> {
        let inner = self.lock();
        let index = position(&inner, id)?;
        Ok(inner.entries[index].logs.list())
    }

    /// 全部规则合并后的访问日志，按时间从新到旧排列（“运行日志”）。
    pub fn all_logs(&self) -> Vec<AccessLog> {
        let mut logs: Vec<AccessLog> = self.lock().entries.iter().flat_map(|entry| entry.logs.list()).collect();
        // 稳定排序：同一秒内保持各规则原有的先后顺序。
        logs.sort_by(|a, b| b.time.cmp(&a.time));
        logs
    }

    /// 获取规则列表的锁。锁中毒时仍然使用内部数据，避免一次 panic 之后所有请求都失败。
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|err| err.into_inner())
    }
}

/// 根据规则 id 查找下标，找不到返回 `NotFound`。
fn position(inner: &Inner, id: &str) -> Result<usize, WebServiceError> {
    inner
        .entries
        .iter()
        .position(|entry| entry.record.id == id)
        .ok_or_else(|| WebServiceError::NotFound(id.to_string()))
}

/// 当前全部规则的持久化记录副本，用于整段写回配置文件。
fn records_of(inner: &Inner) -> Vec<RuleRecord> {
    inner.entries.iter().map(|entry| entry.record.clone()).collect()
}

/// 校验、规范化设置，并为子规则分配 id。
///
/// 请求中已有且在本规则内未重复的子规则 id 原样保留（保证访问日志等能对应上）；
/// id 为空或与同规则内前面的子规则重复时分配新 id。
fn prepare(spec: RuleSpec, groups: &[String]) -> Result<RuleSpec, WebServiceError> {
    let mut spec = spec.normalized().map_err(WebServiceError::Invalid)?;
    // 子规则只能引用分组列表中已有的分组，空串表示未分组。
    if let Some(missing) = referenced_groups(&spec).into_iter().find(|group| !groups.contains(group)) {
        return Err(WebServiceError::Invalid(format!("分组不存在: {missing}，请先在分组管理中添加")));
    }
    let mut used: Vec<String> = Vec::new();
    let mut assign = |sub: &mut SubRuleSpec| {
        if sub.id.is_empty() || used.contains(&sub.id) {
            sub.id = new_id();
        }
        used.push(sub.id.clone());
    };
    spec.sub_rules.iter_mut().for_each(&mut assign);
    assign(&mut spec.default_rule);
    Ok(spec)
}

/// 按当前设置对规则做一次“停止旧监听、按需启动”。
///
/// 启动失败不返回错误，而是记录在 `status` / `error` 中，保证其他规则不受影响。
fn apply(entry: &mut Entry) {
    // 先丢弃旧监听，端口释放由 runtime 的有限重试兜底。
    entry.running = None;
    entry.error.clear();
    if !entry.record.spec.enabled {
        entry.status = RuleStatus::Stopped;
        return;
    }
    let started = RuleContext::new(&entry.record, entry.stats.clone(), entry.logs.clone())
        .and_then(|ctx| runtime::start(Arc::new(ctx)));
    match started {
        Ok(running) => {
            tracing::info!(rule = %entry.record.id, name = %entry.record.spec.name, "Web 服务规则已启动");
            entry.running = Some(running);
            entry.status = RuleStatus::Running;
        }
        Err(err) => {
            tracing::warn!(rule = %entry.record.id, error = %err, "Web 服务规则启动失败");
            entry.status = RuleStatus::Error;
            entry.error = err;
        }
    }
}

/// 规范化分组名：去掉首尾空白，不能为空，长度不能超过 [`MAX_GROUP_NAME_CHARS`]。
fn normalize_group_name(name: &str) -> Result<String, WebServiceError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(WebServiceError::Invalid("分组名不能为空".to_string()));
    }
    if name.chars().count() > MAX_GROUP_NAME_CHARS {
        return Err(WebServiceError::Invalid(format!("分组名不能超过 {MAX_GROUP_NAME_CHARS} 个字符")));
    }
    Ok(name.to_string())
}

/// 在分组列表中查找分组（名称先去掉首尾空白）。存在时返回规范化后的名称，不存在时报错。
fn existing_group(inner: &Inner, name: &str) -> Result<String, WebServiceError> {
    let name = name.trim();
    if inner.groups.iter().any(|group| group == name) {
        Ok(name.to_string())
    } else {
        Err(WebServiceError::Invalid(format!("分组不存在: {name}")))
    }
}

/// 规则（含默认规则）引用的分组名，已去掉首尾空白，空串不计入。
fn referenced_groups(spec: &RuleSpec) -> Vec<String> {
    spec.sub_rules
        .iter()
        .chain(std::iter::once(&spec.default_rule))
        .map(|sub| sub.group.trim().to_string())
        .filter(|group| !group.is_empty())
        .collect()
}

/// 把规则中引用 `from` 的子规则（含默认规则）改为 `to`；`to` 为空串即取消关联。
fn retarget_group(spec: &mut RuleSpec, from: &str, to: &str) {
    for sub in spec.sub_rules.iter_mut().chain(std::iter::once(&mut spec.default_rule)) {
        if sub.group.trim() == from {
            sub.group = to.to_string();
        }
    }
}

/// 生成 id：纳秒时间戳加进程内自增计数，保证同一进程内不重复。
fn new_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!("{nanos:x}{:x}", COUNTER.fetch_add(1, Ordering::Relaxed))
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, TcpListener as StdListener};
    use std::path::PathBuf;
    use std::time::Duration;

    use axum::Router;
    use axum::http::{HeaderMap, Method, StatusCode, Uri, header};
    use axum::routing::get;
    use base64::Engine;
    use base64::prelude::BASE64_STANDARD;

    use super::*;
    use crate::webservice::model::IpFilterSetting;

    /// 测试用临时配置目录，每次使用前清空，结束后不删除（与 app.rs 的测试一致，便于排查）。
    struct TempDir(PathBuf);

    impl TempDir {
        /// 创建以 `tag` 与进程号区分的临时目录。
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("webstudio-ws-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("创建临时目录");
            Self(dir)
        }
    }

    /// 取一个当前空闲的本地端口。
    fn free_port() -> u16 {
        StdListener::bind((Ipv4Addr::LOCALHOST, 0))
            .expect("绑定临时端口")
            .local_addr()
            .expect("读取端口")
            .port()
    }

    /// 等待端口可以被重新绑定，最多约 3 秒。用于验证停用后端口确实释放。
    fn wait_port_free(port: u16) -> bool {
        for _ in 0..30 {
            if StdListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    }

    /// 测试后端的回显处理：返回方法、URI、Host、X-Forwarded-For 与请求体。
    async fn echo(method: Method, uri: Uri, headers: HeaderMap, body: String) -> String {
        let text = |name: &str| headers.get(name).and_then(|value| value.to_str().ok()).unwrap_or("-").to_string();
        format!("{method} {uri} host={} xff={} body={body}", text("host"), text("x-forwarded-for"))
    }

    /// 启动测试后端，返回其端口。`/redirect` 返回指向自身的 302，用于验证自动反代重定向。
    async fn spawn_backend() -> u16 {
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .expect("绑定后端端口");
        let port = listener.local_addr().expect("读取后端端口").port();
        let app = Router::new()
            .route(
                "/redirect",
                get(move || async move {
                    (StatusCode::FOUND, [(header::LOCATION, format!("http://127.0.0.1:{port}/target"))])
                }),
            )
            .fallback(echo);
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        port
    }

    /// 构造一条子规则：指定前端域名与后端端口。
    fn sub(frontend: &str, backend_port: u16) -> SubRuleSpec {
        SubRuleSpec {
            frontend_addrs: vec![frontend.to_string()],
            backend_addrs: vec![format!("http://127.0.0.1:{backend_port}")],
            ..SubRuleSpec::default()
        }
    }

    /// 构造一条只监听本机 IPv4 的规则，便于在测试环境中运行。规则默认关闭，测试需要开启时显式设置 `enabled`。
    fn rule(port: u16, subs: Vec<SubRuleSpec>) -> RuleSpec {
        RuleSpec {
            enabled: true,
            listen_ipv4: true,
            listen_ipv6: false,
            listen_addr: "127.0.0.1".to_string(),
            listen_port: port,
            sub_rules: subs,
            ..RuleSpec::default()
        }
    }

    /// 不跟随重定向的 HTTP 客户端，便于断言 302 与 Location。
    fn client() -> reqwest::Client {
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("创建测试客户端")
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn 反向代理端到端_转发_上传_重定向_认证与日志() {
        let dir = TempDir::new("proxy-flow");
        let manager = WebServiceManager::load(ConfigStore::new(&dir.0)).expect("加载配置");
        let backend = spawn_backend().await;
        let port = free_port();

        let mut main_sub = sub("app.test.local", backend);
        main_sub.auto_redirect = true;
        let mut auth_sub = sub("auth.test.local", backend);
        auth_sub.basic_auth = true;
        let mut spec = rule(port, vec![main_sub, auth_sub]);
        spec.auth_lines = vec!["alice:secret".to_string()];
        let view = manager.create(spec).expect("创建规则");
        assert_eq!(view.status, RuleStatus::Running, "启动失败: {}", view.error);

        let client = client();
        let base = format!("http://127.0.0.1:{port}");

        // 1. 按 Host 转发：路径与查询串原样拼到后端，并追加 X-Forwarded-For。
        let resp = client
            .get(format!("{base}/hello?x=1"))
            .header("host", "app.test.local")
            .send()
            .await
            .expect("请求应当成功");
        assert_eq!(resp.status(), 200);
        let body = resp.text().await.expect("读取响应");
        assert!(body.starts_with("GET /hello?x=1 "), "{body}");
        assert!(body.contains("xff=127.0.0.1"), "应追加 X-Forwarded-For: {body}");
        assert!(body.contains("host=app.test.local"), "默认保留访问域名: {body}");

        // 2. 上传：请求体被转发，上行字节计入统计。
        let resp = client
            .post(format!("{base}/upload"))
            .header("host", "app.test.local")
            .body("hello")
            .send()
            .await
            .expect("请求应当成功");
        assert!(resp.text().await.expect("读取响应").ends_with("body=hello"));

        // 3. 自动反代重定向：后端 Location 中的后端地址改写为前端域名。
        let resp = client
            .get(format!("{base}/redirect"))
            .header("host", "app.test.local")
            .send()
            .await
            .expect("请求应当成功");
        assert_eq!(resp.status(), 302);
        assert_eq!(resp.headers()["location"], "http://app.test.local/target");

        // 4. 未匹配域名且默认规则无后端：404。
        let resp = client
            .get(format!("{base}/"))
            .header("host", "unknown.local")
            .send()
            .await
            .expect("请求应当成功");
        assert_eq!(resp.status(), 404);

        // 5. 基本认证：无凭证 401 且带 WWW-Authenticate；凭证正确则转发。
        let resp = client
            .get(format!("{base}/secret"))
            .header("host", "auth.test.local")
            .send()
            .await
            .expect("请求应当成功");
        assert_eq!(resp.status(), 401);
        assert!(resp.headers().contains_key("www-authenticate"));
        let token = BASE64_STANDARD.encode("alice:secret");
        let resp = client
            .get(format!("{base}/secret"))
            .header("host", "auth.test.local")
            .header("authorization", format!("Basic {token}"))
            .send()
            .await
            .expect("请求应当成功");
        assert_eq!(resp.status(), 200);
        let _ = resp.text().await;

        // 6. 统计与访问日志：6 次请求；上行至少 5 字节；日志最新在前。
        let stats = manager.list()[0].stats;
        assert_eq!(stats.requests, 6);
        assert!(stats.upload_bytes >= 5, "上行统计: {stats:?}");
        assert!(stats.download_bytes > 0, "下行统计: {stats:?}");
        let logs = manager.logs(&view.id).expect("读取日志");
        assert_eq!(logs.len(), 6);
        assert_eq!(logs[0].status, 200);
        assert!(logs.iter().any(|log| log.status == 404 && log.host == "unknown.local"));
        assert!(logs.iter().any(|log| log.backend == format!("http://127.0.0.1:{backend}")));

        // 7. 停用后释放端口，重新启用后可再次访问。
        manager.set_enabled(&view.id, false).expect("停用规则");
        assert!(wait_port_free(port), "停用后端口应当释放");
        assert_eq!(manager.list()[0].status, RuleStatus::Stopped);
        manager.set_enabled(&view.id, true).expect("启用规则");
        let resp = client
            .get(format!("{base}/again"))
            .header("host", "app.test.local")
            .send()
            .await
            .expect("重新启用后应当可访问");
        assert_eq!(resp.status(), 200);
    }

    /// 开启失败（端口已被占用）时返回启动失败错误，开关保持关闭且配置中不记为开启；
    /// 端口释放后再次开启成功，状态变为运行中并写入配置。
    #[tokio::test(flavor = "multi_thread")]
    async fn 开启失败时开关保持关闭且不写入配置() {
        let dir = TempDir::new("enable-fail");
        let manager = WebServiceManager::load(ConfigStore::new(&dir.0)).expect("加载配置");
        let backend = spawn_backend().await;
        // 先占用端口，使后续开启必然失败。
        let blocker = StdListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("占用端口");
        let port = blocker.local_addr().expect("读取端口").port();

        // 新建规则默认关闭，且不监听。
        let mut spec = rule(port, vec![sub("app.test.local", backend)]);
        spec.enabled = false;
        let view = manager.create(spec).expect("新建规则");
        assert!(!view.spec.enabled);
        assert_eq!(view.status, RuleStatus::Stopped);

        // 端口被占用时开启失败：返回启动失败，列表中仍为关闭。
        let err = manager.set_enabled(&view.id, true).expect_err("端口被占用时开启应当失败");
        assert!(matches!(err, WebServiceError::StartFailed(_)), "错误: {err:?}");
        let listed = manager.list();
        assert!(!listed[0].spec.enabled);
        assert_eq!(listed[0].status, RuleStatus::Stopped);
        // 配置文件中也不应记为开启。
        let reloaded = WebServiceManager::load(ConfigStore::new(&dir.0)).expect("重新加载配置");
        assert!(!reloaded.list()[0].spec.enabled);

        // 释放端口后再次开启成功：状态运行中，并写入配置。
        drop(blocker);
        assert!(wait_port_free(port), "释放端口后应当可以重新绑定");
        let view = manager.set_enabled(&view.id, true).expect("端口空闲时开启应当成功");
        assert!(view.spec.enabled);
        assert_eq!(view.status, RuleStatus::Running);
        let reloaded = WebServiceManager::load(ConfigStore::new(&dir.0)).expect("重新加载配置");
        assert!(reloaded.list()[0].spec.enabled);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn 规则级ip过滤与_404_封禁生效() {
        let dir = TempDir::new("proxy-guard");
        let manager = WebServiceManager::load(ConfigStore::new(&dir.0)).expect("加载配置");
        let backend = spawn_backend().await;

        // 黑名单包含本机：任何请求都应被 403 拒绝。
        let blocked_port = free_port();
        let mut spec = rule(blocked_port, vec![sub("app.test.local", backend)]);
        spec.ip_filter_mode = IpFilterSetting::Blacklist;
        spec.ip_filter_list = vec!["127.0.0.1".to_string()];
        let blocked = manager.create(spec).expect("创建规则");
        assert_eq!(blocked.status, RuleStatus::Running, "启动失败: {}", blocked.error);
        let resp = client()
            .get(format!("http://127.0.0.1:{blocked_port}/"))
            .header("host", "app.test.local")
            .send()
            .await
            .expect("请求应当成功");
        assert_eq!(resp.status(), 403);

        // 连续 404 超过上限（2）后，同一地址即使访问正确域名也被封禁。
        let port = free_port();
        let mut spec = rule(port, vec![sub("app.test.local", backend)]);
        spec.max_404_per_ip = 2;
        let view = manager.create(spec).expect("创建规则");
        assert_eq!(view.status, RuleStatus::Running, "启动失败: {}", view.error);
        let client = client();
        for _ in 0..3 {
            let resp = client
                .get(format!("http://127.0.0.1:{port}/"))
                .header("host", "unknown.local")
                .send()
                .await
                .expect("请求应当成功");
            assert_eq!(resp.status(), 404);
        }
        let resp = client
            .get(format!("http://127.0.0.1:{port}/"))
            .header("host", "app.test.local")
            .send()
            .await
            .expect("请求应当成功");
        assert_eq!(resp.status(), 403, "超过 404 上限后应被封禁");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn 规则增删改排序与校验错误() {
        let dir = TempDir::new("manager-crud");
        let manager = WebServiceManager::load(ConfigStore::new(&dir.0)).expect("加载配置");
        let backend = spawn_backend().await;
        let first = manager
            .create(rule(free_port(), vec![sub("a.test.local", backend)]))
            .expect("创建第一条");
        let second = manager
            .create(rule(free_port(), vec![sub("b.test.local", backend)]))
            .expect("创建第二条");
        // 子规则 id 由管理器分配，且非空。
        assert!(!first.spec.sub_rules[0].id.is_empty());

        // 校验失败：端口为 0，不改变已有规则。
        let mut bad = rule(0, vec![sub("c.test.local", backend)]);
        bad.listen_port = 0;
        assert!(matches!(manager.create(bad), Err(WebServiceError::Invalid(_))));
        assert_eq!(manager.list().len(), 2);

        // 排序：必须包含全部 id 且各一次。
        let order = manager.reorder(&[second.id.clone(), first.id.clone()]).expect("重排");
        assert_eq!(order[0].id, second.id);
        assert!(matches!(
            manager.reorder(std::slice::from_ref(&first.id)),
            Err(WebServiceError::Invalid(_))
        ));

        // 修改：规则 id 不变，已有子规则 id 保持。
        let sub_id = first.spec.sub_rules[0].id.clone();
        let mut spec = first.spec.clone();
        spec.name = "改名".to_string();
        spec.sub_rules[0].id = sub_id.clone();
        let updated = manager.update(&first.id, spec).expect("修改");
        assert_eq!(updated.id, first.id);
        assert_eq!(updated.spec.sub_rules[0].id, sub_id);

        // 删除：从列表与配置文件中移除；配置文件中保留其他规则。
        manager.remove(&second.id).expect("删除");
        assert_eq!(manager.list().len(), 1);
        assert!(dir.0.join("webservice.toml").exists());
        let reloaded = WebServiceManager::load(ConfigStore::new(&dir.0)).expect("重新加载");
        assert_eq!(reloaded.list().len(), 1);
        assert_eq!(reloaded.list()[0].spec.name, "改名");
        assert!(matches!(manager.remove("missing"), Err(WebServiceError::NotFound(_))));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn 分组增删改会同步关联的规则() {
        let dir = TempDir::new("manager-groups");
        let manager = WebServiceManager::load(ConfigStore::new(&dir.0)).expect("加载配置");
        let backend = spawn_backend().await;

        // 名称去掉首尾空白；空白名、超长名与重名都被拒绝。
        assert_eq!(manager.create_group("  内网  ").expect("新增"), vec!["内网".to_string()]);
        assert!(matches!(manager.create_group("   "), Err(WebServiceError::Invalid(_))));
        assert!(matches!(manager.create_group("内网"), Err(WebServiceError::Invalid(_))));
        assert!(matches!(manager.create_group(&"长".repeat(33)), Err(WebServiceError::Invalid(_))));

        // 子规则引用不在分组列表中的名称时拒绝保存。
        let mut unknown = sub("a.test.local", backend);
        unknown.group = "不存在".to_string();
        assert!(matches!(
            manager.create(rule(free_port(), vec![unknown])),
            Err(WebServiceError::Invalid(_))
        ));

        // 引用已有分组：默认规则也可以引用。
        let mut grouped = sub("a.test.local", backend);
        grouped.group = "内网".to_string();
        let mut with_default = rule(free_port(), vec![grouped]);
        with_default.default_rule.group = "内网".to_string();
        let view = manager.create(with_default).expect("引用已有分组");

        // 旧数据：规则引用了分组列表里没有的名称，加载时补进列表。
        store::save_groups(&ConfigStore::new(&dir.0), &[]).expect("清空分组列表");
        let legacy = WebServiceManager::load(ConfigStore::new(&dir.0)).expect("加载旧数据");
        assert_eq!(legacy.list_groups(), vec!["内网".to_string()]);

        // 重命名：子规则与默认规则的引用一起改名，并写入配置文件。
        manager.rename_group("内网", "办公").expect("重命名");
        let renamed = manager.list();
        assert_eq!(renamed[0].spec.sub_rules[0].group, "办公");
        assert_eq!(renamed[0].spec.default_rule.group, "办公");
        assert_eq!(manager.list_groups(), vec!["办公".to_string()]);
        let after_rename = WebServiceManager::load(ConfigStore::new(&dir.0)).expect("重新加载");
        assert_eq!(after_rename.list()[0].spec.sub_rules[0].group, "办公");

        // 删除：已关联的规则取消关联（改为未分组），规则本身保留。
        manager.remove_group("办公").expect("删除分组");
        assert!(manager.list_groups().is_empty());
        let after_remove = manager.list();
        assert_eq!(after_remove.len(), 1);
        assert_eq!(after_remove[0].id, view.id);
        assert_eq!(after_remove[0].spec.sub_rules[0].group, "");
        assert_eq!(after_remove[0].spec.default_rule.group, "");
        let reloaded = WebServiceManager::load(ConfigStore::new(&dir.0)).expect("删除后重新加载");
        assert!(reloaded.list_groups().is_empty());
        assert_eq!(reloaded.list()[0].spec.sub_rules[0].group, "");

        // 不存在的分组不能改名或删除。
        assert!(matches!(manager.remove_group("办公"), Err(WebServiceError::Invalid(_))));
        assert!(matches!(manager.rename_group("办公", "x"), Err(WebServiceError::Invalid(_))));
    }
}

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

/// 内部可变状态：规则列表，顺序即界面顺序。
struct Inner {
    /// 所有规则。
    entries: Vec<Entry>,
}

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
        loaded.warnings.iter().for_each(|warning| tracing::warn!(%warning, "Web 服务配置存在问题"));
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
            inner: Mutex::new(Inner { entries }),
            warnings: loaded.warnings,
        })
    }

    /// 加载时的配置提示，供界面展示；正常时为空。
    pub fn warnings(&self) -> Vec<String> {
        self.warnings.clone()
    }

    /// 按配置启动所有已启用的规则。单条失败只记录在该规则的错误信息里。
    pub fn start_enabled(&self) {
        let mut inner = self.lock();
        for entry in inner.entries.iter_mut() {
            apply(entry);
        }
    }

    /// 全部规则的视图，顺序与界面一致。
    pub fn list(&self) -> Vec<RuleView> {
        self.lock().entries.iter().map(Entry::view).collect()
    }

    /// 新增规则。规则 id 与子规则 id 由管理器分配。
    pub fn create(&self, spec: RuleSpec) -> Result<RuleView, WebServiceError> {
        let spec = prepare(spec)?;
        let mut inner = self.lock();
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
        let spec = prepare(spec)?;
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
fn prepare(spec: RuleSpec) -> Result<RuleSpec, WebServiceError> {
    let mut spec = spec.normalized().map_err(WebServiceError::Invalid)?;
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
}

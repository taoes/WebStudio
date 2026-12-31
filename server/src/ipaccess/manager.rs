//! IP 访问管理器：持有访问模式与两个名单，负责增删改与防锁死校验。
//!
//! 线程模型：状态放在 `std::sync::Mutex` 中，只在短暂的读写中持有。
//! 每次修改都在草稿上完成，校验通过后才写入文件并替换内存状态（先写文件，成功后再生效）。
//! 请求处理时只通过 [`IpAccessManager::policy`] 取得不可变的策略对象。

use std::net::IpAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use super::error::IpAccessError;
use super::model::{AccessMode, ListKind, Rule, normalize_ip, normalize_remark};
use super::policy::AccessPolicy;
use super::store;
use crate::config::ConfigStore;

/// 访问设置与两个名单的快照，供接口返回。
#[derive(Debug, Clone)]
pub struct Snapshot {
    /// 访问模式。
    pub mode: AccessMode,
    /// 白名单。
    pub whitelist: Vec<Rule>,
    /// 黑名单。
    pub blacklist: Vec<Rule>,
}

/// 内存中的完整状态。
struct State {
    /// 访问模式。
    mode: AccessMode,
    /// 白名单。
    whitelist: Vec<Rule>,
    /// 黑名单。
    blacklist: Vec<Rule>,
    /// 由以上内容构造的策略，请求处理时直接使用。
    policy: Arc<AccessPolicy>,
}

/// 修改过程中的草稿，校验全部通过后才提交。
struct Draft {
    /// 访问模式。
    mode: AccessMode,
    /// 白名单。
    whitelist: Vec<Rule>,
    /// 黑名单。
    blacklist: Vec<Rule>,
}

/// IP 访问管理器。通过 [`Arc`] 在请求之间共享。
pub struct IpAccessManager {
    /// `ipaccess.toml` 的存储位置。
    store: ConfigStore,
    /// 内存状态。
    state: Mutex<State>,
    /// 加载时的配置问题提示。
    warnings: Vec<String>,
}

impl IpAccessManager {
    /// 从配置文件加载访问设置与名单。
    pub fn load(store: ConfigStore) -> Result<Self, IpAccessError> {
        let (mode, mode_warnings) = store::load_mode(&store)?;
        let (whitelist, white_warnings) = store::load_rules(&store, ListKind::Whitelist)?;
        let (blacklist, black_warnings) = store::load_rules(&store, ListKind::Blacklist)?;
        let policy = build_policy(mode, &whitelist, &blacklist)?;
        let warnings = [mode_warnings, white_warnings, black_warnings].concat();
        warnings.iter().for_each(|warning| tracing::warn!(%warning, "IP 访问配置存在问题"));
        tracing::info!(
            mode = ?mode,
            whitelist = whitelist.len(),
            blacklist = blacklist.len(),
            "IP 访问配置已加载"
        );
        Ok(Self {
            store,
            state: Mutex::new(State {
                mode,
                whitelist,
                blacklist,
                policy: Arc::new(policy),
            }),
            warnings,
        })
    }

    /// 加载时的配置问题提示。
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// 当前访问设置与名单的副本。
    pub fn snapshot(&self) -> Snapshot {
        let state = self.lock();
        Snapshot {
            mode: state.mode,
            whitelist: state.whitelist.clone(),
            blacklist: state.blacklist.clone(),
        }
    }

    /// 当前策略。请求处理时调用，返回的 Arc 可以在锁外使用。
    pub fn policy(&self) -> Arc<AccessPolicy> {
        Arc::clone(&self.lock().policy)
    }

    /// 修改访问模式。若新模式会把来源 `client` 拒之门外，则拒绝修改。
    pub fn set_mode(&self, mode: AccessMode, client: IpAddr) -> Result<AccessMode, IpAccessError> {
        self.commit(client, |draft| {
            draft.mode = mode;
            Ok(mode)
        })
    }

    /// 新增名单条目。IP 或网段会被规范化，同一名单内不允许重复。
    pub fn add_rule(&self, kind: ListKind, ip: &str, remark: &str, client: IpAddr) -> Result<Rule, IpAccessError> {
        let ip = normalize_ip(ip)?;
        let remark = normalize_remark(remark)?;
        self.commit(client, |draft| {
            let list = list_mut(draft, kind);
            if list.iter().any(|rule| rule.ip == ip) {
                return Err(IpAccessError::Invalid(format!("{ip} 已在名单中")));
            }
            let rule = Rule {
                id: new_id(),
                ip: ip.clone(),
                remark: remark.clone(),
            };
            list.push(rule.clone());
            Ok(rule)
        })
    }

    /// 修改名单条目的 IP 与备注。
    pub fn update_rule(
        &self,
        kind: ListKind,
        id: &str,
        ip: &str,
        remark: &str,
        client: IpAddr,
    ) -> Result<Rule, IpAccessError> {
        let ip = normalize_ip(ip)?;
        let remark = normalize_remark(remark)?;
        self.commit(client, |draft| {
            let list = list_mut(draft, kind);
            if list.iter().any(|rule| rule.ip == ip && rule.id != id) {
                return Err(IpAccessError::Invalid(format!("{ip} 已在名单中")));
            }
            let rule = list
                .iter_mut()
                .find(|rule| rule.id == id)
                .ok_or_else(|| IpAccessError::NotFound(id.to_string()))?;
            rule.ip = ip.clone();
            rule.remark = remark.clone();
            Ok(rule.clone())
        })
    }

    /// 删除名单条目。若删除后会把来源 `client` 拒之门外，则拒绝删除。
    pub fn delete_rule(&self, kind: ListKind, id: &str, client: IpAddr) -> Result<(), IpAccessError> {
        self.commit(client, |draft| {
            let list = list_mut(draft, kind);
            let index = list
                .iter()
                .position(|rule| rule.id == id)
                .ok_or_else(|| IpAccessError::NotFound(id.to_string()))?;
            list.remove(index);
            Ok(())
        })
    }

    /// 在草稿上执行修改，校验防锁死后写入文件并替换内存状态。
    ///
    /// 防锁死：若修改后的策略不允许发起修改的客户端访问，则拒绝提交。
    /// 回环地址本身始终放行，因此只有远程管理员会受此约束。
    fn commit<T>(
        &self,
        client: IpAddr,
        change: impl FnOnce(&mut Draft) -> Result<T, IpAccessError>,
    ) -> Result<T, IpAccessError> {
        let mut state = self.lock();
        let mut draft = Draft {
            mode: state.mode,
            whitelist: state.whitelist.clone(),
            blacklist: state.blacklist.clone(),
        };
        let output = change(&mut draft)?;

        let policy = build_policy(draft.mode, &draft.whitelist, &draft.blacklist)?;
        if !policy.allows(client) {
            return Err(IpAccessError::Invalid(format!(
                "此修改会把当前访问 IP {} 拒之门外，已取消。请先把它加入白名单，或从黑名单中移除",
                client.to_canonical()
            )));
        }

        store::save(&self.store, draft.mode, &draft.whitelist, &draft.blacklist)?;
        state.mode = draft.mode;
        state.whitelist = draft.whitelist;
        state.blacklist = draft.blacklist;
        state.policy = Arc::new(policy);
        Ok(output)
    }

    /// 获取状态锁。锁中毒时数据仍然完整，直接取回继续使用。
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// 根据种类取得草稿中对应的名单。
fn list_mut(draft: &mut Draft, kind: ListKind) -> &mut Vec<Rule> {
    match kind {
        ListKind::Whitelist => &mut draft.whitelist,
        ListKind::Blacklist => &mut draft.blacklist,
    }
}

/// 由模式与名单构造策略。名单条目已规范化，这里的错误属于内部错误。
fn build_policy(mode: AccessMode, whitelist: &[Rule], blacklist: &[Rule]) -> Result<AccessPolicy, IpAccessError> {
    let white: Vec<String> = whitelist.iter().map(|rule| rule.ip.clone()).collect();
    let black: Vec<String> = blacklist.iter().map(|rule| rule.ip.clone()).collect();
    AccessPolicy::build(mode, &white, &black).map_err(IpAccessError::Internal)
}

/// 生成规则 id：纳秒时间戳加进程内计数器。
fn new_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!("{nanos:x}{:x}", COUNTER.fetch_add(1, Ordering::Relaxed))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 临时配置目录，测试结束后删除。
    struct TempDir(std::path::PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("webstudio-ipaccess-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("创建临时目录");
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn 白名单模式不能把当前远程地址拒之门外() {
        let dir = TempDir::new("lockout");
        let manager = IpAccessManager::load(ConfigStore::new(&dir.0)).unwrap();
        let client = ip("192.168.1.20");

        // 名单为空时切换白名单会锁死远程客户端，应被拒绝
        let err = manager.set_mode(AccessMode::Whitelist, client).unwrap_err();
        assert!(err.to_string().contains("拒之门外"), "实际: {err}");
        assert_eq!(manager.snapshot().mode, AccessMode::Off);

        // 先把自己加入白名单，再切换即可
        manager.add_rule(ListKind::Whitelist, "192.168.1.0/24", "办公网", client).unwrap();
        assert_eq!(manager.set_mode(AccessMode::Whitelist, client).unwrap(), AccessMode::Whitelist);
        assert!(manager.policy().allows(client));
    }

    #[test]
    fn 黑名单不能加入当前远程地址() {
        let dir = TempDir::new("self-block");
        let manager = IpAccessManager::load(ConfigStore::new(&dir.0)).unwrap();
        let client = ip("10.0.0.8");
        manager.set_mode(AccessMode::Blacklist, client).unwrap();
        let err = manager.add_rule(ListKind::Blacklist, "10.0.0.8", "", client).unwrap_err();
        assert!(err.to_string().contains("拒之门外"), "实际: {err}");
    }

    #[test]
    fn 名单条目去重并支持修改与删除() {
        let dir = TempDir::new("crud");
        let manager = IpAccessManager::load(ConfigStore::new(&dir.0)).unwrap();
        let client = ip("127.0.0.1");

        let rule = manager.add_rule(ListKind::Blacklist, "8.8.8.8", "dns", client).unwrap();
        assert!(manager.add_rule(ListKind::Blacklist, "8.8.8.8/32", "", client).is_err(), "规范化后应视为重复");

        let updated = manager
            .update_rule(ListKind::Blacklist, &rule.id, "1.1.1.0/24", "cf", client)
            .unwrap();
        assert_eq!(updated.ip, "1.1.1.0/24");

        manager.delete_rule(ListKind::Blacklist, &rule.id, client).unwrap();
        assert!(manager.snapshot().blacklist.is_empty());
        assert!(matches!(
            manager.delete_rule(ListKind::Blacklist, &rule.id, client),
            Err(IpAccessError::NotFound(_))
        ));
    }

    #[test]
    fn 设置在重新加载后仍然生效() {
        let dir = TempDir::new("reload");
        let client = ip("127.0.0.1");
        {
            let manager = IpAccessManager::load(ConfigStore::new(&dir.0)).unwrap();
            manager.add_rule(ListKind::Blacklist, "5.5.5.5", "x", client).unwrap();
            manager.set_mode(AccessMode::Blacklist, client).unwrap();
        }
        let manager = IpAccessManager::load(ConfigStore::new(&dir.0)).unwrap();
        let snapshot = manager.snapshot();
        assert_eq!(snapshot.mode, AccessMode::Blacklist);
        assert_eq!(snapshot.blacklist.len(), 1);
        assert!(!manager.policy().allows(ip("5.5.5.5")));
    }
}

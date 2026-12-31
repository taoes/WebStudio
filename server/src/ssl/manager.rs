//! SSL 证书管理器：持有证书列表，负责导入、自签、ACME 申请、续期与删除。
//!
//! 线程模型：
//! - 证书列表放在 `std::sync::Mutex` 中，只在短暂的读写中持有，不跨 `await`；
//! - 写操作遵循“先写文件、成功后再更新内存”，文件写失败时内存与磁盘保持一致；
//! - ACME 申请在 `tokio` 任务中执行，结束后回写记录状态。进程重启时仍处于申请中的记录标记为失败。

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use toml::Value;

use super::acme::{self, Issued, IssueParams};
use super::error::SslError;
use super::export::{self, Archive};
use super::keys;
use super::model::{
    AcmeAccount, AcmeConfig, CaKind, CertRecord, CertSource, CertStatus, EabCredential, KeyAlgorithm,
    RENEW_BEFORE_SECS, decode_hmac_key, normalize_ca_url, normalize_domains, normalize_email, normalize_remark,
};
use super::pem::{self, CertInfo};
use super::store;
use crate::config::ConfigStore;

/// 自动续期的检查间隔。
const RENEW_CHECK_INTERVAL: Duration = Duration::from_secs(3600);

/// 通过接口提交的 ACME 申请参数（已由 API 层把字符串解析为枚举，但尚未校验）。
#[derive(Debug, Clone)]
pub struct AcmeInput {
    /// 备注。
    pub remark: String,
    /// 颁发机构。
    pub ca: CaKind,
    /// 自定义目录地址，仅 `Custom` 时使用。
    pub ca_url: String,
    /// EAB 凭据，未启用时为 None。
    pub eab: Option<EabCredential>,
    /// 域名列表（原始输入）。
    pub domains: Vec<String>,
    /// 邮箱。
    pub email: String,
    /// 私钥算法。
    pub key_algorithm: KeyAlgorithm,
    /// Cloudflare API 令牌，自签证书时忽略。
    pub cf_token: String,
    /// 是否自动续期。
    pub auto_renew: bool,
}

/// 证书管理器。通过 [`Arc`] 在请求与后台任务之间共享。
pub struct SslManager {
    /// `ssl.toml` 的存储位置。
    store: ConfigStore,
    /// 证书列表，写入时先持久化再替换。
    certs: Mutex<Vec<CertRecord>>,
    /// 无法解析而保留的原始条目，保存时原样写回。
    preserved: Vec<Value>,
    /// 加载时的配置问题提示。
    warnings: Vec<String>,
}

impl SslManager {
    /// 从配置文件加载证书列表。上次退出时仍在申请中的记录会被标记为失败。
    pub fn load(store: ConfigStore) -> Result<Self, SslError> {
        let loaded = store::load(&store)?;
        loaded.warnings.iter().for_each(|warning| tracing::warn!(%warning, "证书配置存在问题"));
        let mut certs = loaded.certs;
        let mut changed = false;
        for cert in certs.iter_mut().filter(|cert| cert.status == CertStatus::Issuing) {
            cert.status = CertStatus::Failed;
            cert.error = "服务重启，申请已中断，请重新申请".to_string();
            changed = true;
        }
        if changed {
            store::save(&store, &certs, &loaded.preserved)?;
        }
        tracing::info!(certs = certs.len(), "证书配置已加载");
        Ok(Self {
            store,
            certs: Mutex::new(certs),
            preserved: loaded.preserved,
            warnings: loaded.warnings,
        })
    }

    /// 配置加载时的提示。
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// 返回全部证书记录的副本（包含私钥，只能在服务内部使用，API 层需裁剪）。
    pub fn list(&self) -> Vec<CertRecord> {
        self.lock().clone()
    }

    /// 按 id 查找证书记录。
    pub fn get(&self, id: &str) -> Option<CertRecord> {
        self.lock().iter().find(|cert| cert.id == id).cloned()
    }

    /// 导入上传或粘贴的证书与私钥。校验通过后保存，域名与有效期取自证书本身。
    pub fn import(&self, remark: &str, source: CertSource, cert_pem: &str, key_pem: &str) -> Result<CertRecord, SslError> {
        if source == CertSource::Acme {
            return Err(SslError::Invalid("导入方式只能是文件或粘贴".to_string()));
        }
        let remark = normalize_remark(remark)?;
        let cert_pem = cert_pem.trim().to_string();
        let key_pem = key_pem.trim().to_string();
        let info = pem::validate_pair(&cert_pem, &key_pem)?;
        let now = now_secs();
        let record = CertRecord {
            id: new_id(),
            remark: default_remark(&remark, &info.domains),
            source,
            status: CertStatus::Ready,
            domains: info.domains.clone(),
            not_before: info.not_before,
            not_after: info.not_after,
            error: String::new(),
            cert_pem,
            key_pem,
            acme: None,
            created_at: now,
            updated_at: now,
        };
        self.append(record.clone())?;
        Ok(record)
    }

    /// 校验并创建 ACME 申请（或自签证书）。
    ///
    /// ACME 申请会先以“申请中”状态入库，随后在后台完成；自签证书同步生成并直接可用。
    /// 需要在 tokio 运行时上下文中调用。
    pub fn create_acme(self: &Arc<Self>, input: AcmeInput) -> Result<CertRecord, SslError> {
        let remark = normalize_remark(&input.remark)?;
        let self_signed = input.ca == CaKind::SelfSigned;
        let domains = normalize_domains(&input.domains, self_signed)?;
        let email = normalize_email(&input.email)?;
        let ca_url = if input.ca == CaKind::Custom {
            normalize_ca_url(&input.ca_url)?
        } else {
            input.ca.fixed_directory().unwrap_or_default().to_string()
        };
        let eab = validate_eab(input.ca, input.eab)?;
        let cf_token = if self_signed {
            String::new()
        } else {
            let token = input.cf_token.trim().to_string();
            if token.is_empty() {
                return Err(SslError::Invalid("请填写 Cloudflare API 令牌".to_string()));
            }
            token
        };
        let now = now_secs();
        let account = if self_signed { None } else { self.shared_account(&ca_url) };
        let acme = AcmeConfig {
            ca: input.ca,
            ca_url,
            email,
            key_algorithm: input.key_algorithm,
            auto_renew: input.auto_renew,
            eab,
            cf_token,
            account,
        };
        let mut record = CertRecord {
            id: new_id(),
            remark: default_remark(&remark, &domains),
            source: CertSource::Acme,
            status: CertStatus::Issuing,
            domains,
            not_before: 0,
            not_after: 0,
            error: String::new(),
            cert_pem: String::new(),
            key_pem: String::new(),
            acme: Some(acme),
            created_at: now,
            updated_at: now,
        };

        if self_signed {
            // 自签证书无需等待 CA，直接生成并保存。
            let (cert_pem, key_pem) = keys::self_signed(&record.domains, input.key_algorithm)?;
            let info = pem::validate_pair(&cert_pem, &key_pem)?;
            apply_info(&mut record, &info);
            record.status = CertStatus::Ready;
            record.cert_pem = cert_pem;
            record.key_pem = key_pem;
            self.append(record.clone())?;
            return Ok(record);
        }

        self.append(record.clone())?;
        self.spawn_issue(record.id.clone());
        record.status = CertStatus::Issuing;
        Ok(record)
    }

    /// 重新申请一张 ACME 证书（或自签证书）。仅对未在申请中的记录有效。
    pub fn renew(self: &Arc<Self>, id: &str) -> Result<CertRecord, SslError> {
        let record = self.get(id).ok_or_else(|| SslError::NotFound(id.to_string()))?;
        if record.acme.is_none() {
            return Err(SslError::Invalid("只有 ACME 申请的证书可以重新申请".to_string()));
        }
        let updated = self.begin_issue(id)?;
        self.spawn_issue(id.to_string());
        Ok(updated)
    }

    /// 导出证书包（ZIP，含证书、私钥与证书链）。只有状态为“可用”的记录可以导出。
    ///
    /// 返回的内容含私钥，调用方必须已完成登录校验；这里不记录任何证书或私钥内容。
    pub fn export(&self, id: &str) -> Result<Archive, SslError> {
        let cert = self.get(id).ok_or_else(|| SslError::NotFound(id.to_string()))?;
        match cert.status {
            CertStatus::Ready => {}
            CertStatus::Issuing => return Err(SslError::Invalid("证书正在申请中，完成后才能导出".to_string())),
            CertStatus::Failed => {
                return Err(SslError::Invalid("证书申请失败，无法导出，请先重新申请".to_string()));
            }
        }
        let archive = export::build(&cert)?;
        tracing::info!(id = %id, "导出证书包");
        Ok(archive)
    }

    /// 删除证书记录。
    pub fn delete(&self, id: &str) -> Result<(), SslError> {
        let mut certs = self.lock();
        let index = certs
            .iter()
            .position(|cert| cert.id == id)
            .ok_or_else(|| SslError::NotFound(id.to_string()))?;
        let mut next = certs.clone();
        next.remove(index);
        store::save(&self.store, &next, &self.preserved)?;
        *certs = next;
        Ok(())
    }

    /// 启动后台自动续期循环：每小时检查一次，剩余有效期不足 30 天且开启了自动续期的证书会被重新申请。
    /// 续期失败的证书保留旧证书内容并进入“失败”状态，不会被自动反复重试，避免触发 CA 的频率限制。
    pub fn spawn_renew_loop(self: Arc<Self>) {
        tracing::info!(interval = ?RENEW_CHECK_INTERVAL, "证书自动续期检查已启动");
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(RENEW_CHECK_INTERVAL);
            loop {
                ticker.tick().await;
                self.renew_due();
            }
        });
    }

    /// 找出需要续期的证书并开始申请。
    fn renew_due(self: &Arc<Self>) {
        let now = now_secs();
        let due: Vec<String> = self
            .list()
            .into_iter()
            .filter(|cert| cert.status == CertStatus::Ready)
            .filter(|cert| cert.acme.as_ref().is_some_and(|acme| acme.auto_renew))
            .filter(|cert| cert.not_after > 0 && cert.not_after - now < RENEW_BEFORE_SECS)
            .map(|cert| cert.id)
            .collect();
        for id in due {
            match self.begin_issue(&id) {
                Ok(_) => {
                    tracing::info!(id = %id, "证书即将到期，开始自动续期");
                    self.spawn_issue(id);
                }
                Err(err) => tracing::warn!(id = %id, error = %err, "自动续期未能开始"),
            }
        }
    }

    /// 把记录标记为“申请中”并持久化。已在申请中则拒绝，避免重复申请。
    fn begin_issue(&self, id: &str) -> Result<CertRecord, SslError> {
        let mut certs = self.lock();
        let index = certs
            .iter()
            .position(|cert| cert.id == id)
            .ok_or_else(|| SslError::NotFound(id.to_string()))?;
        if certs[index].status == CertStatus::Issuing {
            return Err(SslError::Invalid("证书正在申请中，请稍候".to_string()));
        }
        let mut next = certs.clone();
        next[index].status = CertStatus::Issuing;
        next[index].error = String::new();
        next[index].updated_at = now_secs();
        store::save(&self.store, &next, &self.preserved)?;
        let updated = next[index].clone();
        *certs = next;
        Ok(updated)
    }

    /// 在后台执行申请，结束后回写结果。
    fn spawn_issue(self: &Arc<Self>, id: String) {
        let manager = Arc::clone(self);
        tokio::spawn(async move {
            manager.run_issue(&id).await;
        });
    }

    /// 执行一次申请（ACME 或自签），成功则替换证书内容，失败则记录原因。
    /// 本次新建的 ACME 账户无论申请成败都会写回记录，下一次才能复用。
    async fn run_issue(&self, id: &str) {
        let Some(record) = self.get(id) else { return };
        let Some(acme) = record.acme.clone() else { return };

        let (new_account, outcome): (Option<String>, Result<(Issued, CertInfo), SslError>) =
            if acme.ca == CaKind::SelfSigned {
                let domains = record.domains.clone();
                let alg = acme.key_algorithm;
                let outcome = match tokio::task::spawn_blocking(move || keys::self_signed(&domains, alg)).await {
                    Ok(Ok((cert_pem, key_pem))) => pem::validate_pair(&cert_pem, &key_pem)
                        .map(|info| (Issued { cert_pem, key_pem }, info)),
                    Ok(Err(err)) => Err(err),
                    Err(err) => Err(SslError::Internal(format!("自签证书任务异常: {err}"))),
                };
                (None, outcome)
            } else {
                let params = issue_params(record.domains.clone(), &acme);
                let outcome = acme::issue(&params).await;
                let result = outcome
                    .result
                    .and_then(|issued| pem::validate_pair(&issued.cert_pem, &issued.key_pem).map(|info| (issued, info)));
                (outcome.new_account, result)
            };

        match outcome {
            Ok((issued, info)) => {
                tracing::info!(id = %id, domains = ?info.domains, "证书申请成功");
                self.update(id, |cert| {
                    apply_info(cert, &info);
                    apply_account(cert, new_account);
                    cert.status = CertStatus::Ready;
                    cert.error = String::new();
                    cert.cert_pem = issued.cert_pem;
                    cert.key_pem = issued.key_pem;
                });
            }
            Err(err) => {
                tracing::warn!(id = %id, error = %err, "证书申请失败");
                let message = err.to_string();
                self.update(id, |cert| {
                    apply_account(cert, new_account);
                    cert.status = CertStatus::Failed;
                    cert.error = message;
                });
            }
        }
    }

    /// 查找同一目录下已保存的 ACME 账户，供新申请复用，避免每张证书都新建账户
    /// （Let's Encrypt 对新账户有频率限制）。自签证书与没有账户的目录返回 None。
    fn shared_account(&self, ca_url: &str) -> Option<AcmeAccount> {
        self.lock()
            .iter()
            .filter_map(|cert| cert.acme.as_ref()?.account.as_ref())
            .find(|account| account.ca_url == ca_url)
            .cloned()
    }

    /// 修改指定记录并持久化。记录已被删除或写入失败时只记日志，不影响内存状态。
    fn update<F: FnOnce(&mut CertRecord)>(&self, id: &str, change: F) {
        let mut certs = self.lock();
        let Some(index) = certs.iter().position(|cert| cert.id == id) else { return };
        let mut next = certs.clone();
        change(&mut next[index]);
        next[index].updated_at = now_secs();
        match store::save(&self.store, &next, &self.preserved) {
            Ok(()) => *certs = next,
            Err(err) => tracing::error!(id = %id, error = %err, "保存证书状态失败"),
        }
    }

    /// 追加一条记录并持久化。
    fn append(&self, record: CertRecord) -> Result<(), SslError> {
        let mut certs = self.lock();
        let mut next = certs.clone();
        next.push(record);
        store::save(&self.store, &next, &self.preserved)?;
        *certs = next;
        Ok(())
    }

    /// 获取列表锁。锁中毒（持锁线程 panic）时数据仍然完整，直接取回继续使用。
    fn lock(&self) -> MutexGuard<'_, Vec<CertRecord>> {
        self.certs.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// 校验 EAB 凭据：ZeroSSL 必填；自签证书忽略；其他颁发机构可选，填写了就必须完整。
fn validate_eab(ca: CaKind, eab: Option<EabCredential>) -> Result<Option<EabCredential>, SslError> {
    if ca == CaKind::SelfSigned {
        return Ok(None);
    }
    let Some(eab) = eab else {
        if ca.requires_eab() {
            return Err(SslError::Invalid("ZeroSSL 需要填写 EAB Key ID 与 HMAC Key".to_string()));
        }
        return Ok(None);
    };
    let kid = eab.kid.trim().to_string();
    let hmac_key = eab.hmac_key.trim().to_string();
    if kid.is_empty() || hmac_key.is_empty() {
        return Err(SslError::Invalid("EAB Key ID 与 HMAC Key 需要同时填写".to_string()));
    }
    decode_hmac_key(&hmac_key)?;
    Ok(Some(EabCredential { kid, hmac_key }))
}

/// 把证书信息写入记录的域名与有效期字段。
fn apply_info(record: &mut CertRecord, info: &CertInfo) {
    record.not_before = info.not_before;
    record.not_after = info.not_after;
    if record.source != CertSource::Acme {
        record.domains = info.domains.clone();
    }
}

/// 由记录的 ACME 配置组装一次申请的参数。续期与首次申请走同一条路径，
/// 因此续期时同样会带上已保存的账户，由 `acme::issue` 决定复用还是新建。
fn issue_params(domains: Vec<String>, acme: &AcmeConfig) -> IssueParams {
    IssueParams {
        ca_url: acme.ca_url.clone(),
        eab: acme.eab.clone(),
        email: acme.email.clone(),
        domains,
        cf_token: acme.cf_token.clone(),
        key_algorithm: acme.key_algorithm,
        account: acme.account.clone(),
    }
}

/// 把本次新建的 ACME 账户写回记录，并绑定到记录自己的目录地址上。
/// 没有新账户（复用了旧账户，或记录不是 ACME 来源）时保持原样。
fn apply_account(cert: &mut CertRecord, credentials: Option<String>) {
    let (Some(credentials), Some(acme)) = (credentials, cert.acme.as_mut()) else {
        return;
    };
    acme.account = Some(AcmeAccount {
        ca_url: acme.ca_url.clone(),
        credentials,
    });
}

/// 备注为空时使用第一个域名。
fn default_remark(remark: &str, domains: &[String]) -> String {
    if remark.is_empty() {
        domains.first().cloned().unwrap_or_default()
    } else {
        remark.to_string()
    }
}

/// 当前 Unix 时间（秒）。系统时钟早于 1970 年时返回 0。
fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

/// 生成记录 id：纳秒时间戳加进程内计数器，足够在单机内唯一。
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
    use std::fs;
    use std::path::PathBuf;

    use super::*;
    use crate::config::ConfigModule;

    /// 临时配置目录，测试结束后删除。
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("webstudio-ssl-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).expect("创建临时目录");
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const CA_URL: &str = "https://acme-staging-v02.api.letsencrypt.org/directory";

    /// 构造一条 ACME 来源的记录（不触发任何网络申请）。
    fn acme_record(id: &str, status: CertStatus, account: Option<AcmeAccount>) -> CertRecord {
        CertRecord {
            id: id.to_string(),
            remark: id.to_string(),
            source: CertSource::Acme,
            status,
            domains: vec!["app.example.com".to_string()],
            acme: Some(AcmeConfig {
                ca: CaKind::LetsEncryptStaging,
                ca_url: CA_URL.to_string(),
                email: String::new(),
                key_algorithm: KeyAlgorithm::Rsa2048,
                auto_renew: true,
                eab: None,
                cf_token: "token".to_string(),
                account,
            }),
            created_at: 1,
            updated_at: 1,
            ..Default::default()
        }
    }

    fn saved_account(ca_url: &str) -> AcmeAccount {
        AcmeAccount {
            ca_url: ca_url.to_string(),
            credentials: r#"{"id":"https://ca.test/acct/1","key_pkcs8":"AAAA","directory":"https://ca.test/dir"}"#
                .to_string(),
        }
    }

    /// 直接写入 ssl.toml，模拟旧版本或手工编辑的文件。
    fn write_raw(dir: &TempDir, text: &str) {
        fs::write(ConfigStore::new(&dir.0).path_of(ConfigModule::Ssl), text).expect("写入 ssl.toml");
    }

    #[test]
    fn 账户凭据写入后重新加载仍可读取() {
        let dir = TempDir::new("account-persist");
        let manager = SslManager::load(ConfigStore::new(&dir.0)).expect("加载");
        manager
            .append(acme_record("a1", CertStatus::Failed, None))
            .expect("写入记录");

        let account = saved_account(CA_URL);
        manager.update("a1", |cert| apply_account(cert, Some(account.credentials.clone())));
        drop(manager);

        let reloaded = SslManager::load(ConfigStore::new(&dir.0)).expect("重新加载");
        let got = reloaded.get("a1").and_then(|cert| cert.acme).and_then(|acme| acme.account);
        assert_eq!(got, Some(AcmeAccount { ca_url: CA_URL.to_string(), ..account }));
    }

    #[cfg(unix)]
    #[test]
    fn 保存账户后配置文件权限仍为_0600() {
        use std::os::unix::fs::PermissionsExt;

        let dir = TempDir::new("account-perm");
        let manager = SslManager::load(ConfigStore::new(&dir.0)).expect("加载");
        manager.append(acme_record("a1", CertStatus::Failed, None)).expect("写入记录");
        manager.update("a1", |cert| apply_account(cert, Some("{}".to_string())));

        let path = ConfigStore::new(&dir.0).path_of(ConfigModule::Ssl);
        let mode = fs::metadata(path).expect("读取文件信息").permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "ssl.toml 含账户私钥，权限必须为 0600");
    }

    #[test]
    fn 旧版本记录没有账户字段也能加载() {
        let dir = TempDir::new("legacy");
        write_raw(
            &dir,
            r#"
[certs]
list = [ { id = "old1", remark = "旧记录", source = "acme", status = "ready", domains = ["app.example.com"], not_before = 1, not_after = 2, cert_pem = "", key_pem = "", acme = { ca = "letsencrypt", ca_url = "https://acme-v02.api.letsencrypt.org/directory", email = "", key_algorithm = "RSA2048", auto_renew = true, cf_token = "tok" }, created_at = 1, updated_at = 1 } ]
"#,
        );

        let manager = SslManager::load(ConfigStore::new(&dir.0)).expect("旧格式应可加载");
        assert!(manager.warnings().is_empty(), "{:?}", manager.warnings());
        let cert = manager.get("old1").expect("记录存在");
        let acme = cert.acme.expect("ACME 配置存在");
        assert_eq!(acme.account, None, "旧记录没有账户，首次续期时才会新建");
        assert_eq!(acme.cf_token, "tok");
    }

    #[test]
    fn 续期时复用已保存的账户而不是新建() {
        let dir = TempDir::new("renew-reuse");
        let manager = Arc::new(SslManager::load(ConfigStore::new(&dir.0)).expect("加载"));
        let account = saved_account(CA_URL);
        manager
            .append(acme_record("a1", CertStatus::Ready, Some(account.clone())))
            .expect("写入记录");

        // 续期会先把状态改为“申请中”，账户必须保留，否则下一步会被当成没有账户而新建。
        let began = manager.begin_issue("a1").expect("开始续期");
        assert_eq!(began.acme.as_ref().and_then(|acme| acme.account.clone()), Some(account.clone()));

        // 申请参数带上已保存的账户；acme::issue 会据此复用而不是调用 create。
        let acme = began.acme.expect("ACME 配置存在");
        let params = issue_params(began.domains.clone(), &acme);
        assert_eq!(params.account, Some(account));
    }

    #[test]
    fn 新申请复用同一目录下已有的账户() {
        let dir = TempDir::new("shared-account");
        let manager = SslManager::load(ConfigStore::new(&dir.0)).expect("加载");
        let account = saved_account(CA_URL);
        manager
            .append(acme_record("a1", CertStatus::Ready, Some(account.clone())))
            .expect("写入记录");

        assert_eq!(manager.shared_account(CA_URL), Some(account));
        // 其他目录（如正式环境）不共用 staging 的账户。
        assert_eq!(manager.shared_account("https://acme-v02.api.letsencrypt.org/directory"), None);
    }

    #[test]
    fn 申请中或失败的证书不能导出() {
        let dir = TempDir::new("export-status");
        write_raw(
            &dir,
            r#"
[certs]
list = [
  { id = "issuing1", remark = "申请中", source = "acme", status = "issuing", domains = ["a.test"], acme = { ca = "letsencrypt", ca_url = "https://x.test/dir", key_algorithm = "RSA2048", cf_token = "t" } },
  { id = "failed1", remark = "失败", source = "acme", status = "failed", error = "boom", domains = ["b.test"], acme = { ca = "letsencrypt", ca_url = "https://x.test/dir", key_algorithm = "RSA2048", cf_token = "t" } },
]
"#,
        );
        let manager = SslManager::load(ConfigStore::new(&dir.0)).expect("加载");
        // 启动时仍处于申请中的记录会被标记为失败，导出同样被拒绝。
        assert!(matches!(manager.export("issuing1"), Err(SslError::Invalid(_))));
        assert!(matches!(manager.export("failed1"), Err(SslError::Invalid(_))));
        assert!(matches!(manager.export("missing"), Err(SslError::NotFound(_))));
    }
}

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
use super::keys;
use super::model::{
    AcmeConfig, CaKind, CertRecord, CertSource, CertStatus, EabCredential, KeyAlgorithm, RENEW_BEFORE_SECS,
    decode_hmac_key, normalize_ca_url, normalize_domains, normalize_email, normalize_remark,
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
        let acme = AcmeConfig {
            ca: input.ca,
            ca_url,
            email,
            key_algorithm: input.key_algorithm,
            auto_renew: input.auto_renew,
            eab,
            cf_token,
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
    async fn run_issue(&self, id: &str) {
        let Some(record) = self.get(id) else { return };
        let Some(acme) = record.acme.clone() else { return };
        let domains = record.domains.clone();

        let outcome: Result<(Issued, CertInfo), SslError> = if acme.ca == CaKind::SelfSigned {
            let alg = acme.key_algorithm;
            match tokio::task::spawn_blocking(move || keys::self_signed(&domains, alg)).await {
                Ok(Ok((cert_pem, key_pem))) => pem::validate_pair(&cert_pem, &key_pem)
                    .map(|info| (Issued { cert_pem, key_pem }, info)),
                Ok(Err(err)) => Err(err),
                Err(err) => Err(SslError::Internal(format!("自签证书任务异常: {err}"))),
            }
        } else {
            let params = IssueParams {
                ca_url: acme.ca_url.clone(),
                eab: acme.eab.clone(),
                email: acme.email.clone(),
                domains,
                cf_token: acme.cf_token.clone(),
                key_algorithm: acme.key_algorithm,
            };
            match acme::issue(&params).await {
                Ok(issued) => pem::validate_pair(&issued.cert_pem, &issued.key_pem).map(|info| (issued, info)),
                Err(err) => Err(err),
            }
        };

        match outcome {
            Ok((issued, info)) => {
                tracing::info!(id = %id, domains = ?info.domains, "证书申请成功");
                self.update(id, |cert| {
                    apply_info(cert, &info);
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
                    cert.status = CertStatus::Failed;
                    cert.error = message;
                });
            }
        }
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

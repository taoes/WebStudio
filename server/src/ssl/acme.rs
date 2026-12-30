//! ACME 申请流程（RFC 8555），基于 instant-acme，验证方式固定为 DNS-01（Cloudflare）。
//!
//! 流程：创建账户（可带 EAB）→ 创建订单 → 为每个未验证的授权创建 `_acme-challenge` TXT 记录
//! → 等待 DNS 传播 → 通知 CA 验证 → 轮询订单就绪 → 提交 CSR → 取回证书链。
//! 无论成功与否，TXT 记录都会被删除。

use std::time::Duration;

use instant_acme::{
    Account, AuthorizationStatus, ChallengeType, ExternalAccountKey, Identifier, NewAccount, NewOrder, OrderStatus,
    RetryPolicy,
};

use super::cloudflare::{Cloudflare, TxtRecord};
use super::error::SslError;
use super::keys;
use super::model::{EabCredential, KeyAlgorithm, decode_hmac_key};

/// 创建 TXT 记录后等待的 DNS 传播时间。Cloudflare 权威服务器即时生效，留出余量给 CA 的递归缓存。
const DNS_PROPAGATION_DELAY: Duration = Duration::from_secs(20);
/// 等待订单就绪（授权全部验证通过）的超时时间。
const ORDER_READY_TIMEOUT: Duration = Duration::from_secs(180);
/// 等待 CA 签发证书的超时时间。
const CERT_TIMEOUT: Duration = Duration::from_secs(120);

/// 一次申请所需的参数（已校验）。
#[derive(Debug, Clone)]
pub struct IssueParams {
    /// ACME 目录地址。
    pub ca_url: String,
    /// EAB 凭据，未启用时为 None。
    pub eab: Option<EabCredential>,
    /// 账户邮箱，空字符串表示不填写。
    pub email: String,
    /// 需要申请的域名，可以包含通配符域名（如 `*.example.com`）。
    pub domains: Vec<String>,
    /// Cloudflare API 令牌。
    pub cf_token: String,
    /// 私钥算法。
    pub key_algorithm: KeyAlgorithm,
}

/// 申请成功的结果。
#[derive(Debug, Clone)]
pub struct Issued {
    /// 证书链（PEM）。
    pub cert_pem: String,
    /// 私钥（PEM）。
    pub key_pem: String,
}

/// 一条已创建、待清理的 TXT 记录。
type Created = Vec<TxtRecord>;

/// 执行一次完整的 ACME 申请。
pub async fn issue(params: &IssueParams) -> Result<Issued, SslError> {
    let cf = Cloudflare::new(&params.cf_token)?;
    let mut created: Created = Vec::new();
    let result = run(params, &cf, &mut created).await;
    // 无论成功失败都清理验证记录，避免残留影响下一次申请。清理失败只记日志。
    for record in &created {
        if let Err(err) = cf.delete_txt(record).await {
            tracing::warn!(error = %err, "删除 ACME 验证用 TXT 记录失败，请手动清理");
        }
    }
    result
}

/// 申请主流程。已创建的 TXT 记录追加到 `created`，由调用方统一清理。
async fn run(params: &IssueParams, cf: &Cloudflare, created: &mut Created) -> Result<Issued, SslError> {
    let account = create_account(params).await?;

    let identifiers: Vec<Identifier> = params.domains.iter().map(|domain| Identifier::Dns(domain.clone())).collect();
    let mut order = account
        .new_order(&NewOrder::new(&identifiers))
        .await
        .map_err(acme_error)?;

    // 第一轮：为每个未通过验证的授权创建 TXT 记录。
    {
        let mut authorizations = order.authorizations();
        while let Some(item) = authorizations.next().await {
            let mut authorization = item.map_err(acme_error)?;
            if matches!(authorization.status, AuthorizationStatus::Valid) {
                continue;
            }
            let base = base_domain(&authorization.identifier().to_string());
            let challenge = authorization
                .challenge(ChallengeType::Dns01)
                .ok_or_else(|| SslError::Acme(format!("CA 没有为 {base} 提供 DNS-01 验证方式")))?;
            let value = challenge.key_authorization().dns_value();
            let name = format!("_acme-challenge.{base}");
            let record = cf.create_txt(&base, &name, &value).await?;
            created.push(record);
        }
    }

    // 第二轮：等待传播后通知 CA 开始验证。
    if !created.is_empty() {
        tokio::time::sleep(DNS_PROPAGATION_DELAY).await;
        let mut authorizations = order.authorizations();
        while let Some(item) = authorizations.next().await {
            let mut authorization = item.map_err(acme_error)?;
            if !matches!(authorization.status, AuthorizationStatus::Pending) {
                continue;
            }
            let mut challenge = authorization
                .challenge(ChallengeType::Dns01)
                .ok_or_else(|| SslError::Acme("CA 没有提供 DNS-01 验证方式".to_string()))?;
            challenge.set_ready().await.map_err(acme_error)?;
        }
    }

    let status = order
        .poll_ready(&RetryPolicy::new().timeout(ORDER_READY_TIMEOUT))
        .await
        .map_err(acme_error)?;
    if !matches!(status, OrderStatus::Ready) {
        return Err(SslError::Acme("CA 判定域名验证失败，请检查域名解析与令牌权限".to_string()));
    }

    // 私钥与 CSR 的生成是 CPU 密集操作，放到阻塞线程中执行。
    let domains = params.domains.clone();
    let alg = params.key_algorithm;
    let (csr, key_pem) = tokio::task::spawn_blocking(move || keys::prepare_csr(&domains, alg))
        .await
        .map_err(|err| SslError::Internal(format!("密钥生成任务异常: {err}")))??;

    order.finalize_csr(&csr).await.map_err(acme_error)?;
    let cert_pem = order
        .poll_certificate(&RetryPolicy::new().timeout(CERT_TIMEOUT))
        .await
        .map_err(acme_error)?;

    Ok(Issued { cert_pem, key_pem })
}

/// 创建 ACME 账户。ZeroSSL 等需要 EAB 时在此绑定。
async fn create_account(params: &IssueParams) -> Result<Account, SslError> {
    let builder = Account::builder().map_err(acme_error)?;
    let mailto = format!("mailto:{}", params.email);
    let contacts: Vec<&str> = if params.email.is_empty() { Vec::new() } else { vec![mailto.as_str()] };
    let eab_key = match &params.eab {
        Some(eab) => {
            let secret = decode_hmac_key(&eab.hmac_key)?;
            Some(ExternalAccountKey::new(eab.kid.clone(), &secret))
        }
        None => None,
    };
    let new_account = NewAccount {
        contact: &contacts,
        terms_of_service_agreed: true,
        only_return_existing: false,
    };
    let (account, _credentials) = builder
        .create(&new_account, params.ca_url.clone(), eab_key.as_ref())
        .await
        .map_err(acme_error)?;
    Ok(account)
}

/// 去掉通配符前缀，得到用于查找区域与拼接记录名的基础域名。
fn base_domain(identifier: &str) -> String {
    identifier.strip_prefix("*.").unwrap_or(identifier).to_string()
}

/// 把 instant-acme 的错误转换为面向用户的 ACME 错误。
fn acme_error(err: instant_acme::Error) -> SslError {
    SslError::Acme(format!("ACME 请求失败: {err}"))
}

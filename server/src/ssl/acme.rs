//! ACME 申请流程（RFC 8555），基于 instant-acme，验证方式固定为 DNS-01（Cloudflare）。
//!
//! 流程：获取账户（复用已保存的凭据，没有则新建并可带 EAB）→ 创建订单 → 为每个未验证的授权创建
//! `_acme-challenge` TXT 记录 → 等待 DNS 传播 → 通知 CA 验证 → 轮询订单就绪 → 提交 CSR → 取回证书链。
//! 无论成功与否，TXT 记录都会被删除。

use std::time::Duration;

use instant_acme::{
    Account, AccountCredentials, AuthorizationStatus, ChallengeType, ExternalAccountKey, Identifier, NewAccount,
    NewOrder, OrderStatus, RetryPolicy,
};

use super::cloudflare::{Cloudflare, TxtRecord};
use super::error::SslError;
use super::keys;
use super::model::{AcmeAccount, EabCredential, KeyAlgorithm, decode_hmac_key};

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
    /// 已保存的 ACME 账户。与 `ca_url` 一致且能解析时复用，否则新建账户。
    pub account: Option<AcmeAccount>,
}

/// 申请成功的结果。
#[derive(Debug, Clone)]
pub struct Issued {
    /// 证书链（PEM）。
    pub cert_pem: String,
    /// 私钥（PEM）。
    pub key_pem: String,
}

/// 一次申请的结果。账户与申请结果分开返回：即使申请中途失败，本次新建的账户也要保存，
/// 否则下一次重试会再新建一个账户。
pub struct IssueOutcome {
    /// 本次新建的账户凭据（JSON 文本，含账户私钥，属敏感信息）。复用已有账户时为 None。
    pub new_account: Option<String>,
    /// 申请结果。
    pub result: Result<Issued, SslError>,
}

/// 一条已创建、待清理的 TXT 记录。
type Created = Vec<TxtRecord>;

/// 执行一次完整的 ACME 申请。
pub async fn issue(params: &IssueParams) -> IssueOutcome {
    let mut new_account = None;
    let result = match Cloudflare::new(&params.cf_token) {
        Ok(cf) => {
            let mut created: Created = Vec::new();
            let result = run(params, &cf, &mut created, &mut new_account).await;
            // 无论成功失败都清理验证记录，避免残留影响下一次申请。清理失败只记日志。
            for record in &created {
                if let Err(err) = cf.delete_txt(record).await {
                    tracing::warn!(error = %err, "删除 ACME 验证用 TXT 记录失败，请手动清理");
                }
            }
            result
        }
        Err(err) => Err(err),
    };
    IssueOutcome { new_account, result }
}

/// 申请主流程。已创建的 TXT 记录追加到 `created`，由调用方统一清理；
/// 新建的账户凭据写入 `created_account`，由调用方保存。
async fn run(
    params: &IssueParams,
    cf: &Cloudflare,
    created: &mut Created,
    created_account: &mut Option<String>,
) -> Result<Issued, SslError> {
    let account = get_account(params, created_account).await?;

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

/// 获取 ACME 账户：凭据可复用时用 [`Account::builder`] 的 `from_credentials` 恢复，
/// 否则新建（ZeroSSL 等需要 EAB 时在此绑定），并把新凭据写入 `created_account`。
///
/// 凭据恢复失败（网络或 CA 异常）时直接返回错误，不静默新建：静默新建会让每次失败都多出一个账户。
async fn get_account(params: &IssueParams, created_account: &mut Option<String>) -> Result<Account, SslError> {
    let builder = Account::builder().map_err(acme_error)?;
    if let Some(credentials) = reusable_credentials(params.account.as_ref(), &params.ca_url) {
        return builder.from_credentials(credentials).await.map_err(acme_error);
    }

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
    let (account, credentials) = builder
        .create(&new_account, params.ca_url.clone(), eab_key.as_ref())
        .await
        .map_err(acme_error)?;
    // 序列化失败只可能来自内部错误，错误信息不包含凭据内容。
    let json = serde_json::to_string(&credentials)
        .map_err(|err| SslError::Internal(format!("序列化 ACME 账户凭据失败: {err}")))?;
    *created_account = Some(json);
    Ok(account)
}

/// 取出可复用的账户凭据。
///
/// 只有目录地址与保存时一致、且 JSON 能解析时才复用：账户绑定在某个目录上，
/// 把正式环境的账户用到 staging（或反过来）会直接失败。解析失败只记日志，不输出内容，
/// 返回 None 后由调用方新建账户，并覆盖掉损坏的旧值。
pub(super) fn reusable_credentials(saved: Option<&AcmeAccount>, ca_url: &str) -> Option<AccountCredentials> {
    let saved = saved?;
    if saved.ca_url != ca_url {
        tracing::warn!(saved = %saved.ca_url, current = %ca_url, "已保存的 ACME 账户属于其他目录，将新建账户");
        return None;
    }
    match serde_json::from_str::<AccountCredentials>(&saved.credentials) {
        Ok(credentials) => Some(credentials),
        Err(err) => {
            tracing::warn!(error = %err, "已保存的 ACME 账户凭据无法解析，将新建账户");
            None
        }
    }
}

/// 去掉通配符前缀，得到用于查找区域与拼接记录名的基础域名。
fn base_domain(identifier: &str) -> String {
    identifier.strip_prefix("*.").unwrap_or(identifier).to_string()
}

/// 把 instant-acme 的错误转换为面向用户的 ACME 错误。
fn acme_error(err: instant_acme::Error) -> SslError {
    SslError::Acme(format!("ACME 请求失败: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use base64::prelude::BASE64_URL_SAFE_NO_PAD;
    use rcgen::{KeyPair, PKCS_ECDSA_P256_SHA256};

    /// 构造一份与 instant-acme 序列化格式一致的凭据 JSON（私钥为真实的 PKCS#8 DER）。
    fn credentials_json(ca_url: &str) -> String {
        let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).expect("生成测试密钥");
        let der = key.serialize_der();
        serde_json::json!({
            "id": "https://ca.test/acct/1",
            "key_pkcs8": BASE64_URL_SAFE_NO_PAD.encode(der),
            "directory": ca_url,
        })
        .to_string()
    }

    #[test]
    fn 目录一致且凭据可解析时复用() {
        let saved = AcmeAccount {
            ca_url: "https://ca.test/dir".to_string(),
            credentials: credentials_json("https://ca.test/dir"),
        };
        let got = reusable_credentials(Some(&saved), "https://ca.test/dir").expect("应当复用");
        // 私钥随凭据一起恢复，说明 JSON 被完整解析而不是只拿到了空壳。
        assert!(!got.private_key().secret_pkcs8_der().is_empty());
    }

    #[test]
    fn 没有保存或目录不一致时新建() {
        let saved = AcmeAccount {
            ca_url: "https://ca.test/dir".to_string(),
            credentials: credentials_json("https://ca.test/dir"),
        };
        assert!(reusable_credentials(None, "https://ca.test/dir").is_none());
        // staging 与正式环境的账户互不通用。
        assert!(reusable_credentials(Some(&saved), "https://other.test/dir").is_none());
    }

    #[test]
    fn 凭据损坏时新建而不是失败() {
        let saved = AcmeAccount {
            ca_url: "https://ca.test/dir".to_string(),
            credentials: "{不是合法的 JSON".to_string(),
        };
        assert!(reusable_credentials(Some(&saved), "https://ca.test/dir").is_none());
    }
}

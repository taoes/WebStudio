//! SSL 证书的数据模型与输入校验。
//!
//! [`CertRecord`] 同时是 `ssl.toml` 的存储结构（snake_case 键）。其中的私钥与 API 令牌
//! 只在存储层与申请流程内部使用；对前端的视图在 `api::ssl` 中单独裁剪，不会返回这些字段。

use std::fmt;
use std::net::IpAddr;

use base64::Engine;
use base64::prelude::{BASE64_STANDARD, BASE64_URL_SAFE, BASE64_URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};

use super::error::SslError;

/// 备注的最大字符数。
pub const REMARK_MAX_CHARS: usize = 64;
/// 单个证书允许的域名数量上限，防止误粘贴大量内容。
pub const MAX_DOMAINS: usize = 100;
/// 证书剩余有效期不足该秒数时自动续期（30 天）。
pub const RENEW_BEFORE_SECS: i64 = 30 * 24 * 3600;
/// 自签证书的有效期（天）。
pub const SELF_SIGNED_DAYS: i64 = 365;

/// 证书来源，即页面上的「添加方式」。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CertSource {
    /// 上传证书与私钥文件。前端读取文件内容后以 PEM 文本提交，服务端不接收文件。
    #[default]
    Upload,
    /// 粘贴 PEM 文本。
    Paste,
    /// 由 ACME 自动申请，或本地生成的自签证书（颁发机构为 `self_signed`）。
    Acme,
}

/// 证书状态。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CertStatus {
    /// 证书可用。
    #[default]
    Ready,
    /// 正在申请或续期中。
    Issuing,
    /// 最近一次申请或续期失败，`error` 给出原因；若之前已有证书，仍保留旧证书内容。
    Failed,
}

/// 证书颁发机构（ACME 目录），取值即存储与接口中的字符串。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CaKind {
    /// Let's Encrypt 正式环境。
    #[default]
    #[serde(rename = "letsencrypt")]
    LetsEncrypt,
    /// Let's Encrypt 测试环境（staging），证书不受浏览器信任，仅用于测试。
    #[serde(rename = "letsencrypt_staging")]
    LetsEncryptStaging,
    /// ZeroSSL，必须提供 EAB 凭据。
    #[serde(rename = "zerossl")]
    ZeroSsl,
    /// 本地生成的自签证书，不经过 ACME，仅用于测试。
    #[serde(rename = "self_signed")]
    SelfSigned,
    /// 自定义 ACME 目录地址，由用户填写。
    #[serde(rename = "custom")]
    Custom,
}

impl CaKind {
    /// 固定的 ACME 目录地址。自签证书不使用 ACME，自定义地址由用户提供，两者都返回 None。
    pub fn fixed_directory(self) -> Option<&'static str> {
        match self {
            Self::LetsEncrypt => Some("https://acme-v02.api.letsencrypt.org/directory"),
            Self::LetsEncryptStaging => Some("https://acme-staging-v02.api.letsencrypt.org/directory"),
            Self::ZeroSsl => Some("https://acme.zerossl.com/v2/DV90"),
            Self::SelfSigned | Self::Custom => None,
        }
    }

    /// 是否必须提供 EAB 凭据。ZeroSSL 的 ACME 账户必须经过 EAB 绑定。
    pub fn requires_eab(self) -> bool {
        matches!(self, Self::ZeroSsl)
    }
}

/// 证书私钥算法，即页面上的「算法选择」。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeyAlgorithm {
    /// RSA 2048 位（默认）。
    #[default]
    #[serde(rename = "RSA2048")]
    Rsa2048,
    /// RSA 3072 位。
    #[serde(rename = "RSA3072")]
    Rsa3072,
    /// RSA 4096 位。
    #[serde(rename = "RSA4096")]
    Rsa4096,
    /// ECDSA P-256。
    #[serde(rename = "EC256")]
    Ec256,
    /// ECDSA P-384。
    #[serde(rename = "EC384")]
    Ec384,
}

/// EAB（External Account Binding）凭据，ZeroSSL 等机构用来把 ACME 账户绑定到已有账号。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EabCredential {
    /// EAB Key ID（kid）。
    pub kid: String,
    /// EAB HMAC Key，机构给出的 base64 编码文本。属于敏感信息，不会返回给前端。
    pub hmac_key: String,
}

/// 已保存的 ACME 账户凭据。
///
/// 续期与新申请都优先复用这里保存的账户，而不是每次新建：ACME 账户是续期的前提，
/// 每次新建既浪费 CA 的账户额度，也让旧账户下的订单无法管理。
///
/// 凭据含账户私钥，属于敏感信息：只存在于 `ssl.toml`（权限 0600），不返回给前端，也不写入日志。
/// `Debug` 手动实现，避免被调试输出带出私钥。
#[derive(Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AcmeAccount {
    /// 账户所在的 ACME 目录地址。账户只能在同一目录下使用（如 staging 与正式环境互不相通），
    /// 与 [`AcmeConfig::ca_url`] 不一致时不复用。
    pub ca_url: String,
    /// instant-acme 的 `AccountCredentials` 序列化后的 JSON 文本（含账户私钥）。
    /// 以字符串保存而不是嵌套表，是因为 TOML 不支持 null，而凭据内部有可选字段。
    pub credentials: String,
}

impl fmt::Debug for AcmeAccount {
    /// 只输出目录地址，凭据内容不输出。
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AcmeAccount")
            .field("ca_url", &self.ca_url)
            .finish_non_exhaustive()
    }
}

/// ACME 申请的配置，用于续期时重新申请。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AcmeConfig {
    /// 颁发机构。
    pub ca: CaKind,
    /// 实际使用的 ACME 目录地址；自签证书为空。
    pub ca_url: String,
    /// 账户邮箱，留空表示不填写联系方式。
    pub email: String,
    /// 私钥算法。
    pub key_algorithm: KeyAlgorithm,
    /// 剩余有效期不足 30 天时是否自动续期。
    pub auto_renew: bool,
    /// EAB 凭据，未启用时为 None。
    pub eab: Option<EabCredential>,
    /// Cloudflare API 令牌（DNS-01 验证用）。属于敏感信息，不会返回给前端。
    pub cf_token: String,
    /// 已保存的 ACME 账户凭据。旧版本 `ssl.toml` 没有该字段，加载时为 None；
    /// 申请或续期时若为 None 则新建账户并写回，之后一直复用。不会返回给前端。
    pub account: Option<AcmeAccount>,
}

/// 证书记录，对应 `ssl.toml` 中 `[certs] list` 的一项。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CertRecord {
    /// 记录 id，由服务端生成。
    pub id: String,
    /// 备注，留空时页面显示第一个域名。
    pub remark: String,
    /// 添加方式。
    pub source: CertSource,
    /// 当前状态。
    pub status: CertStatus,
    /// 证书覆盖的域名或 IP：导入时取自证书扩展，申请时取自用户填写。
    pub domains: Vec<String>,
    /// 生效时间（Unix 秒），0 表示未知。
    pub not_before: i64,
    /// 到期时间（Unix 秒），0 表示未知。
    pub not_after: i64,
    /// 最近一次申请或续期失败的原因，正常时为空字符串。
    pub error: String,
    /// 证书链（PEM）。申请中且从未成功过时为空。
    pub cert_pem: String,
    /// 私钥（PEM）。属于敏感信息，不会返回给前端。
    pub key_pem: String,
    /// ACME 申请配置，仅 ACME 来源的证书有值。
    pub acme: Option<AcmeConfig>,
    /// 创建时间（Unix 秒）。
    pub created_at: i64,
    /// 最近更新时间（Unix 秒）。
    pub updated_at: i64,
}

/// 规范化备注：去掉首尾空白，并限制长度。
pub fn normalize_remark(raw: &str) -> Result<String, SslError> {
    let remark = raw.trim().to_string();
    if remark.chars().count() > REMARK_MAX_CHARS {
        return Err(SslError::Invalid(format!("备注不能超过 {REMARK_MAX_CHARS} 个字符")));
    }
    Ok(remark)
}

/// 规范化域名列表：转小写、去空白与空行、去重，并检查格式。
///
/// `allow_ip` 为 false 时拒绝 IP 地址（ACME 的 DNS-01 验证只能证明域名的所有权）。
pub fn normalize_domains(raw: &[String], allow_ip: bool) -> Result<Vec<String>, SslError> {
    let mut domains: Vec<String> = Vec::new();
    for item in raw {
        let name = item.trim().to_ascii_lowercase();
        if name.is_empty() || domains.contains(&name) {
            continue;
        }
        if name.parse::<IpAddr>().is_ok() {
            if !allow_ip {
                return Err(SslError::Invalid(format!("ACME 证书不支持 IP 地址（{name}），请改用域名")));
            }
        } else if !is_valid_dns_name(&name) {
            return Err(SslError::Invalid(format!("域名格式不正确: {name}")));
        }
        domains.push(name);
    }
    if domains.is_empty() {
        return Err(SslError::Invalid("请至少填写一个域名".to_string()));
    }
    if domains.len() > MAX_DOMAINS {
        return Err(SslError::Invalid(format!("域名数量不能超过 {MAX_DOMAINS} 个")));
    }
    Ok(domains)
}

/// 判断是否为合法的 DNS 名称。只允许最左侧一个 `*` 作为通配符标签，且其后至少还有一级。
fn is_valid_dns_name(name: &str) -> bool {
    if name.len() > 253 {
        return false;
    }
    let labels: Vec<&str> = name.split('.').collect();
    labels.iter().enumerate().all(|(index, label)| {
        let wildcard = index == 0 && *label == "*" && labels.len() > 1;
        wildcard || is_valid_label(label)
    })
}

/// 判断单个 DNS 标签：字母、数字与连字符，不以连字符开头或结尾，长度 1–63。
fn is_valid_label(label: &str) -> bool {
    !label.is_empty()
        && label.len() <= 63
        && !label.starts_with('-')
        && !label.ends_with('-')
        && label.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

/// 规范化邮箱：允许为空；非空时做基础格式检查，服务端不做严格的 RFC 校验。
pub fn normalize_email(raw: &str) -> Result<String, SslError> {
    let email = raw.trim().to_string();
    if email.is_empty() {
        return Ok(email);
    }
    let valid = !email.chars().any(char::is_whitespace)
        && email.split_once('@').is_some_and(|(user, host)| {
            !user.is_empty() && host.contains('.') && !host.starts_with('.') && !host.ends_with('.')
        });
    if !valid {
        return Err(SslError::Invalid(format!("邮箱格式不正确: {email}")));
    }
    Ok(email)
}

/// 规范化自定义 ACME 目录地址，必须以 `https://` 或 `http://` 开头且不含空白。
pub fn normalize_ca_url(raw: &str) -> Result<String, SslError> {
    let url = raw.trim().to_string();
    let scheme_ok = url.starts_with("https://") || url.starts_with("http://");
    if !scheme_ok || url.len() <= "https://".len() || url.chars().any(char::is_whitespace) {
        return Err(SslError::Invalid("ACME 目录 URL 需以 https:// 或 http:// 开头".to_string()));
    }
    Ok(url)
}

/// 解码 EAB HMAC Key。机构通常给出 base64url（可能无填充），也兼容标准 base64。
pub fn decode_hmac_key(raw: &str) -> Result<Vec<u8>, SslError> {
    let text = raw.trim();
    let decoded = BASE64_URL_SAFE_NO_PAD
        .decode(text)
        .or_else(|_| BASE64_URL_SAFE.decode(text))
        .or_else(|_| BASE64_STANDARD.decode(text))
        .map_err(|_| SslError::Invalid("EAB HMAC Key 不是合法的 base64 编码".to_string()))?;
    if decoded.is_empty() {
        return Err(SslError::Invalid("EAB HMAC Key 不能为空".to_string()));
    }
    Ok(decoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    #[test]
    fn 域名规范化去重并跳过空行() {
        let got = normalize_domains(&list(&[" Example.com ", "", "*.example.com", "example.com"]), false).unwrap();
        assert_eq!(got, list(&["example.com", "*.example.com"]));
    }

    #[test]
    fn 域名格式检查() {
        assert!(normalize_domains(&list(&["exa_mple.com"]), false).is_err());
        assert!(normalize_domains(&list(&["foo.*.com"]), false).is_err());
        assert!(normalize_domains(&list(&["-bad.com"]), false).is_err());
        assert!(normalize_domains(&list(&["*"]), false).is_err());
        assert!(normalize_domains(&list(&[]), false).is_err());
    }

    #[test]
    fn acme_不接受_ip_自签可以() {
        assert!(normalize_domains(&list(&["192.168.1.10"]), false).is_err());
        assert_eq!(normalize_domains(&list(&["192.168.1.10"]), true).unwrap(), list(&["192.168.1.10"]));
    }

    #[test]
    fn 邮箱与目录地址校验() {
        assert_eq!(normalize_email("").unwrap(), "");
        assert!(normalize_email("a@b").is_err());
        assert!(normalize_email("a b@c.com").is_err());
        assert!(normalize_ca_url("ftp://x").is_err());
        assert_eq!(normalize_ca_url(" https://ca.local/dir ").unwrap(), "https://ca.local/dir");
    }

    #[test]
    fn hmac_密钥支持多种_base64() {
        let raw = [1u8, 2, 250, 251];
        let url = BASE64_URL_SAFE_NO_PAD.encode(raw);
        assert_eq!(decode_hmac_key(&url).unwrap(), raw);
        assert_eq!(decode_hmac_key(&BASE64_STANDARD.encode(raw)).unwrap(), raw);
        assert!(decode_hmac_key("!!!").is_err());
    }
}

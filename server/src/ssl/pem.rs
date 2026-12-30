//! 证书与私钥的解析与校验。
//!
//! 导入证书（上传或粘贴）时用于：确认证书可解析、私钥可解析、两者互相匹配，
//! 并从证书中取出域名与有效期，展示在列表中。

use std::net::IpAddr;

use rcgen::KeyPair;
use x509_parser::certificate::X509Certificate;
use x509_parser::extensions::GeneralName;
use x509_parser::parse_x509_certificate;
use x509_parser::pem::Pem;

use super::error::SslError;

/// 从证书中提取的信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CertInfo {
    /// 证书覆盖的域名与 IP（来自 SAN；没有 SAN 时取 CN）。
    pub domains: Vec<String>,
    /// 生效时间（Unix 秒）。
    pub not_before: i64,
    /// 到期时间（Unix 秒）。
    pub not_after: i64,
}

/// 校验证书链与私钥：证书可解析、私钥可解析且与证书公钥一致，并返回证书信息。
///
/// 证书链可以包含多个证书，只取第一个（终端实体证书）做校验。
pub fn validate_pair(cert_pem: &str, key_pem: &str) -> Result<CertInfo, SslError> {
    let der = first_certificate_der(cert_pem)?;
    let (_, cert) = parse_x509_certificate(&der)
        .map_err(|_| SslError::Invalid("证书格式不正确，需要 PEM 格式的 X.509 证书".to_string()))?;
    let key = KeyPair::from_pem(key_pem)
        .map_err(|_| SslError::Invalid("私钥无法解析，请确认为 PEM 格式的 PKCS#8、PKCS#1 或 EC 私钥".to_string()))?;
    if cert.public_key().subject_public_key.data.as_ref() != key.public_key_raw() {
        return Err(SslError::Invalid("私钥与证书不匹配".to_string()));
    }
    Ok(CertInfo {
        domains: domains_of(&cert),
        not_before: cert.validity().not_before.timestamp(),
        not_after: cert.validity().not_after.timestamp(),
    })
}

/// 取出 PEM 文本中第一个 `CERTIFICATE` 块的 DER 内容。
fn first_certificate_der(cert_pem: &str) -> Result<Vec<u8>, SslError> {
    for block in Pem::iter_from_buffer(cert_pem.as_bytes()) {
        match block {
            Ok(pem) if pem.label == "CERTIFICATE" => return Ok(pem.contents),
            Ok(_) => continue,
            Err(_) => break,
        }
    }
    Err(SslError::Invalid(
        "未找到证书内容，请确认为 PEM 格式（以 -----BEGIN CERTIFICATE----- 开头）".to_string(),
    ))
}

/// 提取证书覆盖的域名与 IP。优先使用 SAN 扩展，没有时退回 CN。
fn domains_of(cert: &X509Certificate<'_>) -> Vec<String> {
    let mut domains = Vec::new();
    if let Ok(Some(san)) = cert.subject_alternative_name() {
        for name in &san.value.general_names {
            match name {
                GeneralName::DNSName(dns) => domains.push(dns.to_ascii_lowercase()),
                GeneralName::IPAddress(bytes) => {
                    if let Some(ip) = ip_from_bytes(bytes) {
                        domains.push(ip.to_string());
                    }
                }
                _ => {}
            }
        }
    }
    if domains.is_empty() {
        let cn = cert.subject().iter_common_name().next().and_then(|attr| attr.as_str().ok());
        domains.extend(cn.map(str::to_string));
    }
    domains
}

/// 把 SAN 中的原始字节还原为 IP 地址：4 字节为 IPv4，16 字节为 IPv6。
fn ip_from_bytes(bytes: &[u8]) -> Option<IpAddr> {
    match bytes.len() {
        4 => <[u8; 4]>::try_from(bytes).ok().map(IpAddr::from),
        16 => <[u8; 16]>::try_from(bytes).ok().map(IpAddr::from),
        _ => None,
    }
}

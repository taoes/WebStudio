//! 密钥生成、CSR 与自签证书。底层使用 rcgen（aws-lc-rs 后端，支持 RSA 密钥生成）。
//!
//! 这些函数都是 CPU 密集型操作（尤其是 RSA 4096），调用方应放在阻塞线程中执行。

use chrono::{Datelike, TimeDelta, Utc};
use rcgen::{
    CertificateParams, DistinguishedName, DnType, KeyPair, PKCS_ECDSA_P256_SHA256, PKCS_ECDSA_P384_SHA384,
    PKCS_RSA_SHA256, RsaKeySize, date_time_ymd,
};

use super::error::SslError;
use super::model::{KeyAlgorithm, SELF_SIGNED_DAYS};

/// 按算法生成新的私钥。
pub fn generate_key(alg: KeyAlgorithm) -> Result<KeyPair, SslError> {
    let result = match alg {
        KeyAlgorithm::Ec256 => KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256),
        KeyAlgorithm::Ec384 => KeyPair::generate_for(&PKCS_ECDSA_P384_SHA384),
        KeyAlgorithm::Rsa2048 => KeyPair::generate_rsa_for(&PKCS_RSA_SHA256, RsaKeySize::_2048),
        KeyAlgorithm::Rsa3072 => KeyPair::generate_rsa_for(&PKCS_RSA_SHA256, RsaKeySize::_3072),
        KeyAlgorithm::Rsa4096 => KeyPair::generate_rsa_for(&PKCS_RSA_SHA256, RsaKeySize::_4096),
    };
    result.map_err(|err| SslError::Internal(format!("生成私钥失败: {err}")))
}

/// 为 ACME 订单生成 CSR（DER）与对应私钥（PEM）。
///
/// CSR 只携带域名（SAN），不设置主题名：Let's Encrypt 与 ZeroSSL 都只看 SAN。
pub fn prepare_csr(domains: &[String], alg: KeyAlgorithm) -> Result<(Vec<u8>, String), SslError> {
    let key = generate_key(alg)?;
    let mut params = CertificateParams::new(domains.to_vec())
        .map_err(|err| SslError::Internal(format!("构造 CSR 参数失败: {err}")))?;
    params.distinguished_name = DistinguishedName::new();
    let csr = params
        .serialize_request(&key)
        .map_err(|err| SslError::Internal(format!("生成 CSR 失败: {err}")))?;
    Ok((csr.der().as_ref().to_vec(), key.serialize_pem()))
}

/// 生成自签证书，返回 `(证书 PEM, 私钥 PEM)`。仅用于测试：浏览器与客户端不会信任它。
///
/// 第一个域名作为主题 CN，所有域名（含 IP）写入 SAN。有效期从昨天开始，避免客户端时钟略快导致“尚未生效”。
pub fn self_signed(domains: &[String], alg: KeyAlgorithm) -> Result<(String, String), SslError> {
    let key = generate_key(alg)?;
    let mut params = CertificateParams::new(domains.to_vec())
        .map_err(|err| SslError::Internal(format!("构造证书参数失败: {err}")))?;
    let mut name = DistinguishedName::new();
    name.push(DnType::CommonName, domains.first().cloned().unwrap_or_default());
    params.distinguished_name = name;

    let today = Utc::now().date_naive();
    let start = today - TimeDelta::days(1);
    let end = today + TimeDelta::days(SELF_SIGNED_DAYS);
    params.not_before = date_time_ymd(start.year(), start.month() as u8, start.day() as u8);
    params.not_after = date_time_ymd(end.year(), end.month() as u8, end.day() as u8);

    let cert = params
        .self_signed(&key)
        .map_err(|err| SslError::Internal(format!("生成自签证书失败: {err}")))?;
    Ok((cert.pem(), key.serialize_pem()))
}

#[cfg(test)]
mod tests {
    use super::super::pem;
    use super::*;

    #[test]
    fn 自签证书可以被解析并与私钥匹配() {
        let domains = vec!["example.test".to_string(), "192.168.1.10".to_string()];
        let (cert_pem, key_pem) = self_signed(&domains, KeyAlgorithm::Ec256).unwrap();
        let info = pem::validate_pair(&cert_pem, &key_pem).unwrap();
        assert_eq!(info.domains, domains);
        assert!(info.not_after > info.not_before);
    }

    #[test]
    fn 私钥与证书不匹配时报错() {
        let domains = vec!["a.test".to_string()];
        let (cert_a, _) = self_signed(&domains, KeyAlgorithm::Ec256).unwrap();
        let (_, key_b) = self_signed(&domains, KeyAlgorithm::Ec256).unwrap();
        let err = pem::validate_pair(&cert_a, &key_b).unwrap_err();
        assert!(err.to_string().contains("不匹配"), "实际: {err}");
    }

    #[test]
    fn 非证书文本被拒绝() {
        let err = pem::validate_pair("not a cert", "not a key").unwrap_err();
        assert!(err.to_string().contains("未找到证书"), "实际: {err}");
    }

    #[test]
    fn rsa_2048_密钥可以生成并导出_csr() {
        let (csr, key_pem) = prepare_csr(&["example.test".to_string()], KeyAlgorithm::Rsa2048).unwrap();
        assert!(!csr.is_empty());
        assert!(key_pem.contains("PRIVATE KEY"));
    }
}

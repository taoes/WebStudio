//! 证书导出：把证书、证书链与私钥打包为 ZIP。
//!
//! ZIP 内容：
//! - `cert.pem`：终端实体证书（叶子证书）；
//! - `chain.pem`：中间证书，仅当证书内容中包含中间证书时才有；
//! - `fullchain.pem`：完整证书链（即存储的全部证书内容），多数 Web 服务器直接使用它；
//! - `key.pem`：私钥，ZIP 条目权限为 0600，解压后仅所有者可读。
//!
//! **私钥会离开服务器**。调用方必须已通过登录校验；本模块不记录证书或私钥的任何内容。

use std::io::{Cursor, Write};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use super::error::SslError;
use super::model::CertRecord;

/// PEM 证书块的起始行。
const CERT_BEGIN: &str = "-----BEGIN CERTIFICATE-----";
/// PEM 证书块的结束行。
const CERT_END: &str = "-----END CERTIFICATE-----";
/// 导出文件名（不含 `.zip`）的最大字符数，取自备注或域名时先截断。
const FILE_NAME_MAX_CHARS: usize = 64;
/// 私钥文件在 ZIP 中的权限（仅所有者可读写）。
const KEY_MODE: u32 = 0o600;
/// 其他文件在 ZIP 中的权限。
const PUBLIC_MODE: u32 = 0o644;

/// 导出结果：建议的文件名与 ZIP 内容。
#[derive(Debug)]
pub struct Archive {
    /// 建议的下载文件名，形如 `example.com.zip`，已做安全清理。
    pub file_name: String,
    /// ZIP 文件内容。
    pub bytes: Vec<u8>,
}

/// 把证书记录打包为 ZIP。证书或私钥为空时返回参数错误。
pub fn build(cert: &CertRecord) -> Result<Archive, SslError> {
    let blocks = split_certificates(&cert.cert_pem);
    let Some((leaf, chain)) = blocks.split_first() else {
        return Err(SslError::Invalid("证书内容为空，无法导出".to_string()));
    };
    let key_pem = cert.key_pem.trim();
    if key_pem.is_empty() {
        return Err(SslError::Invalid("私钥为空，无法导出".to_string()));
    }

    let mut entries: Vec<(&str, String, u32)> = vec![("cert.pem", leaf.clone(), PUBLIC_MODE)];
    if !chain.is_empty() {
        entries.push(("chain.pem", chain.concat(), PUBLIC_MODE));
    }
    entries.push(("fullchain.pem", blocks.concat(), PUBLIC_MODE));
    entries.push(("key.pem", format!("{key_pem}\n"), KEY_MODE));

    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, content, mode) in entries {
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .unix_permissions(mode);
        writer.start_file(name, options).map_err(zip_error)?;
        writer.write_all(content.as_bytes()).map_err(io_error)?;
    }
    let bytes = writer.finish().map_err(zip_error)?.into_inner();
    Ok(Archive {
        file_name: archive_file_name(cert),
        bytes,
    })
}

/// 把 PEM 文本拆成多个证书块，每块保留原文并以换行结尾，顺序与原文一致。
///
/// 只识别 `CERTIFICATE` 块，其他类型（如私钥）忽略；未闭合的块也被丢弃。
/// 输入已在导入或申请时校验过，这里不再做 X.509 解析。
pub fn split_certificates(pem: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut current: Option<String> = None;
    for line in pem.lines().map(str::trim) {
        if let Some(block) = current.as_mut() {
            block.push_str(line);
            block.push('\n');
            if line == CERT_END {
                if let Some(done) = current.take() {
                    blocks.push(done);
                }
            }
        } else if line == CERT_BEGIN {
            current = Some(format!("{line}\n"));
        }
    }
    blocks
}

/// 生成导出文件名：优先用备注，备注为空时用第一个域名，都没有时用 `certificate`。
///
/// 只保留字母、数字（含中文）、`-`、`_`、`.`，其余字符替换为 `_`，因此路径分隔符、引号与控制字符
/// 不会进入文件名；首尾的 `.` 与 `_` 会被去掉，避免生成隐藏文件或 `..` 形式的名字。
pub fn archive_file_name(cert: &CertRecord) -> String {
    let fallback_domain = cert.domains.first().map(String::as_str).unwrap_or_default();
    let stem = [cert.remark.as_str(), fallback_domain]
        .into_iter()
        .map(sanitize)
        .find(|name| !name.is_empty())
        .unwrap_or_else(|| "certificate".to_string());
    format!("{stem}.zip")
}

/// 清理单个文件名片段。
fn sanitize(raw: &str) -> String {
    raw.trim()
        .chars()
        .take(FILE_NAME_MAX_CHARS)
        .map(|c| if c.is_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '_' })
        .collect::<String>()
        .trim_matches(|c| c == '.' || c == '_')
        .to_string()
}

/// ZIP 写入错误统一为内部错误，错误信息不包含证书内容。
fn zip_error(err: zip::result::ZipError) -> SslError {
    SslError::Internal(format!("打包证书失败: {err}"))
}

/// IO 错误（写入内存缓冲区时不应出现）统一为内部错误。
fn io_error(err: std::io::Error) -> SslError {
    SslError::Internal(format!("打包证书失败: {err}"))
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;
    use crate::ssl::keys;
    use crate::ssl::model::{CertSource, CertStatus, KeyAlgorithm};

    /// 生成一张自签证书记录，用于导出测试。
    fn self_signed_record(remark: &str) -> CertRecord {
        let domains = vec!["app.test".to_string()];
        let (cert_pem, key_pem) = keys::self_signed(&domains, KeyAlgorithm::Ec256).expect("生成自签证书");
        CertRecord {
            id: "t1".to_string(),
            remark: remark.to_string(),
            source: CertSource::Acme,
            status: CertStatus::Ready,
            domains,
            cert_pem,
            key_pem,
            ..Default::default()
        }
    }

    /// 读取 ZIP 中指定条目的文本内容。
    fn read_entry(bytes: &[u8], name: &str) -> String {
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes.to_vec())).expect("ZIP 可以打开");
        let mut file = archive.by_name(name).expect("条目存在");
        let mut text = String::new();
        file.read_to_string(&mut text).expect("条目为文本");
        text
    }

    #[test]
    fn 导出包含证书私钥与完整链且内容一致() {
        let record = self_signed_record("测试证书");
        let archive = build(&record).expect("导出成功");
        assert_eq!(archive.file_name, "测试证书.zip");

        let zip = zip::ZipArchive::new(Cursor::new(archive.bytes.clone())).expect("ZIP 可以打开");
        let mut names: Vec<String> = zip
            .file_names()
            .filter_map(|name| name.ok().map(|name| name.into_owned()))
            .collect();
        names.sort();
        // 自签证书没有中间证书，因此不包含 chain.pem。
        assert_eq!(names, vec!["cert.pem", "fullchain.pem", "key.pem"]);

        assert_eq!(read_entry(&archive.bytes, "key.pem").trim(), record.key_pem.trim());
        assert_eq!(read_entry(&archive.bytes, "cert.pem").trim(), record.cert_pem.trim());
        assert_eq!(read_entry(&archive.bytes, "fullchain.pem").trim(), record.cert_pem.trim());
    }

    #[test]
    fn 证书内容含中间证书时拆分出链文件() {
        let mut record = self_signed_record("带链");
        let leaf = record.cert_pem.clone();
        let intermediate = keys::self_signed(&["ca.test".to_string()], KeyAlgorithm::Ec256)
            .expect("生成中间证书")
            .0;
        record.cert_pem = format!("{leaf}{intermediate}");

        let archive = build(&record).expect("导出成功");
        assert_eq!(read_entry(&archive.bytes, "cert.pem").trim(), leaf.trim());
        assert_eq!(read_entry(&archive.bytes, "chain.pem").trim(), intermediate.trim());
        assert_eq!(read_entry(&archive.bytes, "fullchain.pem").trim(), record.cert_pem.trim());
    }

    #[test]
    fn 私钥条目权限为仅所有者可读写() {
        let archive = build(&self_signed_record("权限")).expect("导出成功");
        let mut zip = zip::ZipArchive::new(Cursor::new(archive.bytes)).expect("ZIP 可以打开");
        let key = zip.by_name("key.pem").expect("条目存在");
        assert_eq!(key.unix_mode().map(|mode| mode & 0o777), Some(KEY_MODE));
    }

    #[test]
    fn 证书或私钥为空时拒绝导出() {
        let mut record = self_signed_record("空");
        record.key_pem = "  ".to_string();
        assert!(matches!(build(&record), Err(SslError::Invalid(_))));

        record = self_signed_record("空");
        record.cert_pem.clear();
        assert!(matches!(build(&record), Err(SslError::Invalid(_))));
    }

    #[test]
    fn 文件名清理路径与控制字符() {
        let mut record = self_signed_record("../../etc/passwd");
        assert_eq!(archive_file_name(&record), "etc_passwd.zip");

        // 备注只剩空白时退回第一个域名。
        record.remark = "   ".to_string();
        assert_eq!(archive_file_name(&record), "app.test.zip");

        // 通配符与引号被替换，首尾的 `.`、`_` 去掉。
        record.remark = "*.example.com\"".to_string();
        assert_eq!(archive_file_name(&record), "example.com.zip");

        // 没有备注也没有域名时使用固定名字。
        record.remark.clear();
        record.domains.clear();
        assert_eq!(archive_file_name(&record), "certificate.zip");
    }

    #[test]
    fn 文件名超长时截断() {
        let mut record = self_signed_record(&"a".repeat(200));
        record.remark = "a".repeat(200);
        assert_eq!(archive_file_name(&record).len(), FILE_NAME_MAX_CHARS + ".zip".len());
    }

    #[test]
    fn 拆分证书块忽略非证书内容() {
        let pem = "-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----\n\
                   -----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n\
                   -----BEGIN CERTIFICATE-----\nBBBB\n-----END CERTIFICATE-----";
        let blocks = split_certificates(pem);
        assert_eq!(blocks.len(), 2);
        assert!(blocks[0].contains("AAAA") && blocks[1].contains("BBBB"));
    }
}

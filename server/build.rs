//! 构建脚本：启用 `embed-web` 特性时，把 `../web/dist` 预先压缩到 `OUT_DIR/web-embed`，供 `web_assets` 内嵌。
//!
//! - 文本类资源（html/js/css/json/svg/txt）生成 `.br`（brotli）与 `.gz`（gzip）两份压缩副本，原始文件不再嵌入；
//! - 图片等本身已压缩的文件原样复制（再压缩无收益）。
//!
//! 这样二进制中不再保存未压缩的前端代码，压缩在构建时完成一次，运行时只做选择与转发。
//! 未启用该特性时本脚本不做任何事，开发构建不受影响。

use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// 需要预压缩的文本类扩展名（小写）。
const COMPRESSIBLE: &[&str] = &["html", "js", "mjs", "css", "json", "svg", "txt"];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var_os("CARGO_FEATURE_EMBED_WEB").is_none() {
        return;
    }
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR 未设置"));
    let src = manifest_dir.join("..").join("web").join("dist");
    // 目录变化时 cargo 会重新执行本脚本（会检查目录内文件的修改时间）。
    println!("cargo:rerun-if-changed={}", src.display());
    if !src.join("index.html").is_file() {
        panic!("启用 embed-web 需要先构建前端：未找到 {}", src.join("index.html").display());
    }
    let out = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR 未设置")).join("web-embed");
    // 每次都从头生成，避免删除的前端文件残留在输出目录中被打进二进制。
    let _ = fs::remove_dir_all(&out);
    copy_dir(&src, &out);
}

/// 递归处理目录：文本类压缩，其余原样复制。
fn copy_dir(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).expect("创建压缩输出目录失败");
    for entry in fs::read_dir(src).expect("读取 web/dist 失败") {
        let path = entry.expect("读取目录项失败").path();
        let target = dst.join(path.file_name().expect("文件名非法"));
        if path.is_dir() {
            copy_dir(&path, &target);
        } else if is_compressible(&path) {
            write_compressed(&path, &target);
        } else {
            fs::copy(&path, &target).expect("复制资源失败");
        }
    }
}

/// 按扩展名判断是否为文本类资源。
fn is_compressible(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .is_some_and(|ext| COMPRESSIBLE.contains(&ext.as_str()))
}

/// 生成 gzip 与 brotli 两份压缩副本。压缩级别取最高：只在构建时执行一次，换取运行时更小的体积。
fn write_compressed(src: &Path, dst: &Path) {
    let data = fs::read(src).expect("读取资源失败");

    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    gz.write_all(&data).expect("gzip 压缩失败");
    let gz = gz.finish().expect("gzip 压缩失败");
    fs::write(with_suffix(dst, ".gz"), gz).expect("写入 gzip 副本失败");

    let mut br = Vec::new();
    {
        // 参数：缓冲区 4 KiB、质量 11（最高）、窗口 2^22。writer 在作用域结束时写完剩余数据。
        let mut writer = brotli::CompressorWriter::new(&mut br, 4096, 11, 22);
        writer.write_all(&data).expect("brotli 压缩失败");
    }
    fs::write(with_suffix(dst, ".br"), br).expect("写入 brotli 副本失败");
}

/// 在路径末尾追加后缀，例如 `index.html` + `.br` -> `index.html.br`。
fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name: OsString = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

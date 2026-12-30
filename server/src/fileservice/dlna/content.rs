//! DLNA 内容目录：对象 id 的编解码、媒体类型判断、目录浏览。
//!
//! 对象 id 形如下列三种（`b(x)` 为 URL 安全的 base64 无填充编码）：
//! - `0`：根，列出全部共享目录；
//! - `m` + `b(目录 id)`：某个共享目录的根；
//! - `p` + `b(目录 id)` + `.` + `b(相对路径)`：目录或文件。
//!
//! id 只包含 `[A-Za-z0-9_-.]`，因此可以直接放进 URL 路径，无需再转义。
//! 相对路径在解析时逐段检查，并在解析到真实路径后确认仍位于共享目录之内。

use std::fs;
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

use crate::fileservice::model::Mount;

/// 根对象的 id。
pub const ROOT_ID: &str = "0";

/// 根对象在 DIDL 中的标题。
const ROOT_TITLE: &str = "WebStudio";

/// 解析后的对象引用。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObjectRef {
    /// 根，列出全部共享目录。
    Root,
    /// 某个共享目录的根，携带目录 id。
    Mount(String),
    /// 共享目录内的目录或文件；`rel` 为以 `/` 分隔的相对路径，不以 `/` 开头。
    Path { mount_id: String, rel: String },
}

/// DLNA 媒体类别，决定 UPnP class 与是否列出。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    /// 视频。
    Video,
    /// 音频。
    Audio,
    /// 图片。
    Image,
}

/// 文件的 MIME 类型与媒体类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MediaType {
    /// MIME 类型，用于 `res` 的 protocolInfo。
    pub mime: &'static str,
    /// 媒体类别。
    pub kind: MediaKind,
}

/// 扩展名（小写）到媒体类型的对应表。不在表内的文件不会出现在 DLNA 列表中。
const MEDIA_TYPES: &[(&str, MediaType)] = &[
    (
        "mp4",
        MediaType {
            mime: "video/mp4",
            kind: MediaKind::Video,
        },
    ),
    (
        "m4v",
        MediaType {
            mime: "video/mp4",
            kind: MediaKind::Video,
        },
    ),
    (
        "mkv",
        MediaType {
            mime: "video/x-matroska",
            kind: MediaKind::Video,
        },
    ),
    (
        "avi",
        MediaType {
            mime: "video/x-msvideo",
            kind: MediaKind::Video,
        },
    ),
    (
        "mov",
        MediaType {
            mime: "video/quicktime",
            kind: MediaKind::Video,
        },
    ),
    (
        "wmv",
        MediaType {
            mime: "video/x-ms-wmv",
            kind: MediaKind::Video,
        },
    ),
    (
        "ts",
        MediaType {
            mime: "video/mp2t",
            kind: MediaKind::Video,
        },
    ),
    (
        "webm",
        MediaType {
            mime: "video/webm",
            kind: MediaKind::Video,
        },
    ),
    (
        "mpg",
        MediaType {
            mime: "video/mpeg",
            kind: MediaKind::Video,
        },
    ),
    (
        "mpeg",
        MediaType {
            mime: "video/mpeg",
            kind: MediaKind::Video,
        },
    ),
    (
        "mp3",
        MediaType {
            mime: "audio/mpeg",
            kind: MediaKind::Audio,
        },
    ),
    (
        "flac",
        MediaType {
            mime: "audio/flac",
            kind: MediaKind::Audio,
        },
    ),
    (
        "m4a",
        MediaType {
            mime: "audio/mp4",
            kind: MediaKind::Audio,
        },
    ),
    (
        "aac",
        MediaType {
            mime: "audio/aac",
            kind: MediaKind::Audio,
        },
    ),
    (
        "wav",
        MediaType {
            mime: "audio/wav",
            kind: MediaKind::Audio,
        },
    ),
    (
        "ogg",
        MediaType {
            mime: "audio/ogg",
            kind: MediaKind::Audio,
        },
    ),
    (
        "jpg",
        MediaType {
            mime: "image/jpeg",
            kind: MediaKind::Image,
        },
    ),
    (
        "jpeg",
        MediaType {
            mime: "image/jpeg",
            kind: MediaKind::Image,
        },
    ),
    (
        "png",
        MediaType {
            mime: "image/png",
            kind: MediaKind::Image,
        },
    ),
    (
        "gif",
        MediaType {
            mime: "image/gif",
            kind: MediaKind::Image,
        },
    ),
    (
        "webp",
        MediaType {
            mime: "image/webp",
            kind: MediaKind::Image,
        },
    ),
];

/// 根据文件名的扩展名判断媒体类型；无扩展名或不在支持列表中返回 None。
pub fn media_type(file_name: &str) -> Option<MediaType> {
    let (_, ext) = file_name.rsplit_once('.')?;
    let ext = ext.to_ascii_lowercase();
    MEDIA_TYPES
        .iter()
        .find(|(known, _)| *known == ext)
        .map(|(_, media)| *media)
}

/// 媒体类别对应的 UPnP class。
pub fn upnp_class(kind: MediaKind) -> &'static str {
    match kind {
        MediaKind::Video => "object.item.videoItem",
        MediaKind::Audio => "object.item.audioItem.musicTrack",
        MediaKind::Image => "object.item.imageItem.photo",
    }
}

/// 一个待返回给客户端的对象（目录或媒体文件）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Child {
    /// 对象 id。
    pub id: String,
    /// 父对象 id。
    pub parent_id: String,
    /// 显示标题，即文件名或共享目录名。
    pub title: String,
    /// 对象种类。
    pub kind: ChildKind,
}

/// 对象种类。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChildKind {
    /// 目录（容器）。
    Container,
    /// 媒体文件。
    Item {
        /// 媒体类型。
        media: MediaType,
        /// 文件大小（字节）。
        size: u64,
    },
}

/// 把共享目录 id 与相对路径编码为对象 id。`rel` 为空表示该目录的根。
pub fn object_id(mount_id: &str, rel: &str) -> String {
    if rel.is_empty() {
        format!("m{}", URL_SAFE_NO_PAD.encode(mount_id))
    } else {
        format!(
            "p{}.{}",
            URL_SAFE_NO_PAD.encode(mount_id),
            URL_SAFE_NO_PAD.encode(rel)
        )
    }
}

/// 解析对象 id。格式不合法、相对路径不安全时返回 None。
pub fn parse_object_id(id: &str) -> Option<ObjectRef> {
    if id == ROOT_ID {
        return Some(ObjectRef::Root);
    }
    let body = id.get(1..)?;
    match id.as_bytes().first()? {
        b'm' => Some(ObjectRef::Mount(decode(body)?)),
        b'p' => {
            let (mount, rel) = body.split_once('.')?;
            let rel = decode(rel)?;
            safe_segments(&rel)?;
            Some(ObjectRef::Path {
                mount_id: decode(mount)?,
                rel,
            })
        }
        _ => None,
    }
}

/// base64 解码为 UTF-8 字符串。
fn decode(text: &str) -> Option<String> {
    let bytes = URL_SAFE_NO_PAD.decode(text).ok()?;
    String::from_utf8(bytes).ok()
}

/// 把相对路径拆成段，拒绝空段、`.`、`..`、路径分隔符与控制字符。空路径返回空列表。
pub fn safe_segments(rel: &str) -> Option<Vec<&str>> {
    if rel.is_empty() {
        return Some(Vec::new());
    }
    rel.split('/')
        .map(|segment| {
            let bad = segment.is_empty()
                || segment == "."
                || segment == ".."
                || segment.contains('\\')
                || segment.chars().any(char::is_control);
            (!bad).then_some(segment)
        })
        .collect()
}

/// 把相对路径解析为真实路径，并确认结果仍位于共享目录内（跟随符号链接后检查）。
///
/// 与 WebDAV 相同，管理员放入共享目录的符号链接会被跟随；越界的链接会被拒绝。
pub fn resolve(mount_root: &Path, rel: &str) -> Option<PathBuf> {
    let segments = safe_segments(rel)?;
    let mut path = mount_root.to_path_buf();
    path.extend(segments);
    let canonical = path.canonicalize().ok()?;
    let root = mount_root.canonicalize().ok()?;
    canonical.starts_with(&root).then_some(canonical)
}

/// 根目录的子对象：每个共享目录一个容器。
pub fn root_children(mounts: &[Mount]) -> Vec<Child> {
    mounts
        .iter()
        .map(|mount| Child {
            id: object_id(&mount.id, ""),
            parent_id: ROOT_ID.to_string(),
            title: mount.name.clone(),
            kind: ChildKind::Container,
        })
        .collect()
}

/// 列出某个目录下的子对象：目录在前，其后按名称排序；隐藏文件与不支持的文件被跳过。
///
/// 目录无法读取时返回 None，由调用方转为 SOAP 错误。
pub fn list_directory(mount: &Mount, rel: &str) -> Option<Vec<Child>> {
    let root = Path::new(&mount.path);
    let dir = resolve(root, rel)?;
    if !dir.is_dir() {
        return None;
    }
    let parent_id = object_id(&mount.id, rel);
    let mut children: Vec<Child> = fs::read_dir(&dir)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            if name.starts_with('.') {
                return None;
            }
            let child_rel = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            let metadata = fs::metadata(entry.path()).ok()?;
            let kind = if metadata.is_dir() {
                ChildKind::Container
            } else if metadata.is_file() {
                ChildKind::Item {
                    media: media_type(&name)?,
                    size: metadata.len(),
                }
            } else {
                return None;
            };
            Some(Child {
                id: object_id(&mount.id, &child_rel),
                parent_id: parent_id.clone(),
                title: name,
                kind,
            })
        })
        .collect();
    children.sort_by(|a, b| {
        let a_dir = matches!(a.kind, ChildKind::Container);
        let b_dir = matches!(b.kind, ChildKind::Container);
        b_dir
            .cmp(&a_dir)
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
    Some(children)
}

/// 浏览请求的结果：返回的对象与符合条件的总数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowseResult {
    /// 本次返回的对象（已分页）。
    pub children: Vec<Child>,
    /// 符合条件的对象总数，用于客户端分页。
    pub total: usize,
}

/// 执行 Browse 动作。
///
/// - `direct` 为 true 时列出子对象（`BrowseDirectChildren`），否则只返回对象自身（`BrowseMetadata`）；
/// - `start` 与 `count` 分页，`count` 为 0 表示全部；
/// - 对象不存在、不是目录（直接列出时）或所属目录未共享时返回 None。
pub fn browse(
    mounts: &[Mount],
    object: &str,
    direct: bool,
    start: usize,
    count: usize,
) -> Option<BrowseResult> {
    let all = match parse_object_id(object)? {
        ObjectRef::Root => {
            if direct {
                root_children(mounts)
            } else {
                vec![root_container()]
            }
        }
        ObjectRef::Mount(mount_id) => {
            let mount = mounts.iter().find(|mount| mount.id == mount_id)?;
            if direct {
                list_directory(mount, "")?
            } else {
                vec![mount_container(mount)]
            }
        }
        ObjectRef::Path { mount_id, rel } => {
            let mount = mounts.iter().find(|mount| mount.id == mount_id)?;
            if direct {
                list_directory(mount, &rel)?
            } else {
                vec![path_metadata(mount, &rel)?]
            }
        }
    };
    let total = all.len();
    let end = if count == 0 {
        total
    } else {
        start.saturating_add(count).min(total)
    };
    let children = all
        .into_iter()
        .skip(start)
        .take(end.saturating_sub(start))
        .collect();
    Some(BrowseResult { children, total })
}

/// 根对象本身。
fn root_container() -> Child {
    Child {
        id: ROOT_ID.to_string(),
        parent_id: "-1".to_string(),
        title: ROOT_TITLE.to_string(),
        kind: ChildKind::Container,
    }
}

/// 共享目录根对象本身。
fn mount_container(mount: &Mount) -> Child {
    Child {
        id: object_id(&mount.id, ""),
        parent_id: ROOT_ID.to_string(),
        title: mount.name.clone(),
        kind: ChildKind::Container,
    }
}

/// 路径对象（目录或媒体文件）的元数据；不支持的文件类型返回 None。
fn path_metadata(mount: &Mount, rel: &str) -> Option<Child> {
    let root = Path::new(&mount.path);
    let path = resolve(root, rel)?;
    let metadata = fs::metadata(&path).ok()?;
    let name = path.file_name()?.to_string_lossy().into_owned();
    let parent_rel = rel.rsplit_once('/').map(|(parent, _)| parent).unwrap_or("");
    let kind = if metadata.is_dir() {
        ChildKind::Container
    } else if metadata.is_file() {
        ChildKind::Item {
            media: media_type(&name)?,
            size: metadata.len(),
        }
    } else {
        return None;
    };
    Some(Child {
        id: object_id(&mount.id, rel),
        parent_id: object_id(&mount.id, parent_rel),
        title: name,
        kind,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 临时目录：测试结束后删除。
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "webstudio-dlna-content-{tag}-{}",
                std::process::id()
            ));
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

    fn mount(id: &str, name: &str, path: &Path) -> Mount {
        Mount {
            id: id.to_string(),
            name: name.to_string(),
            path: path.to_string_lossy().into_owned(),
        }
    }

    #[test]
    fn 对象_id_往返编码且不含_url_不安全字符() {
        let id = object_id("mount-1", "电影/a b&c.mp4");
        assert!(id.chars().all(|c| c.is_ascii_alphanumeric()
            || c == '_'
            || c == '-'
            || c == '.'
            || c == 'p'));
        assert_eq!(
            parse_object_id(&id),
            Some(ObjectRef::Path {
                mount_id: "mount-1".to_string(),
                rel: "电影/a b&c.mp4".to_string()
            })
        );
        assert_eq!(
            parse_object_id(&object_id("m1", "")),
            Some(ObjectRef::Mount("m1".to_string()))
        );
        assert_eq!(parse_object_id(ROOT_ID), Some(ObjectRef::Root));
    }

    #[test]
    fn 非法对象_id_被拒绝() {
        assert_eq!(parse_object_id(""), None);
        assert_eq!(parse_object_id("x123"), None);
        assert_eq!(parse_object_id("p!!!.!!!"), None);
        // 相对路径中的 .. 在解析对象 id 时即被拒绝。
        let traversal = format!(
            "p{}.{}",
            URL_SAFE_NO_PAD.encode("m1"),
            URL_SAFE_NO_PAD.encode("../etc")
        );
        assert_eq!(parse_object_id(&traversal), None);
    }

    #[test]
    fn 相对路径段检查() {
        assert_eq!(safe_segments("a/b"), Some(vec!["a", "b"]));
        assert_eq!(safe_segments(""), Some(vec![]));
        assert_eq!(safe_segments("a/../b"), None);
        assert_eq!(safe_segments("a//b"), None);
        assert_eq!(safe_segments("./a"), None);
        assert_eq!(safe_segments("a\\b"), None);
    }

    #[test]
    fn 媒体类型按扩展名大小写无关判断() {
        assert_eq!(
            media_type("Movie.MKV").map(|m| m.kind),
            Some(MediaKind::Video)
        );
        assert_eq!(
            media_type("song.flac").map(|m| m.kind),
            Some(MediaKind::Audio)
        );
        assert_eq!(media_type("pic.JPG").map(|m| m.mime), Some("image/jpeg"));
        assert_eq!(media_type("notes.txt"), None);
        assert_eq!(media_type("noext"), None);
    }

    #[test]
    fn 浏览目录只列出媒体与子目录并按目录优先排序() {
        let dir = TempDir::new("list");
        let root = dir.0.join("share");
        fs::create_dir_all(root.join("Season 1")).unwrap();
        fs::write(root.join("b.mp4"), "x").unwrap();
        fs::write(root.join("A.mp3"), "x").unwrap();
        fs::write(root.join("readme.txt"), "x").unwrap();
        fs::write(root.join(".hidden.mp4"), "x").unwrap();
        let shared = mount("m1", "media", &root);

        let result = browse(
            std::slice::from_ref(&shared),
            &object_id("m1", ""),
            true,
            0,
            0,
        )
        .unwrap();
        let titles: Vec<&str> = result.children.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(titles, vec!["Season 1", "A.mp3", "b.mp4"]);
        assert_eq!(result.total, 3);
        assert!(
            result
                .children
                .iter()
                .all(|c| c.parent_id == object_id("m1", ""))
        );
    }

    #[test]
    fn 分页按起始位置与数量返回并给出总数() {
        let dir = TempDir::new("page");
        let root = dir.0.join("share");
        fs::create_dir_all(&root).unwrap();
        for name in ["a.jpg", "b.jpg", "c.jpg", "d.jpg"] {
            fs::write(root.join(name), "x").unwrap();
        }
        let shared = mount("m1", "photos", &root);
        let page = browse(
            std::slice::from_ref(&shared),
            &object_id("m1", ""),
            true,
            1,
            2,
        )
        .unwrap();
        let titles: Vec<&str> = page.children.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(titles, vec!["b.jpg", "c.jpg"]);
        assert_eq!(page.total, 4);
        let beyond = browse(
            std::slice::from_ref(&shared),
            &object_id("m1", ""),
            true,
            10,
            5,
        )
        .unwrap();
        assert!(beyond.children.is_empty());
        assert_eq!(beyond.total, 4);
    }

    #[test]
    fn 元数据浏览返回单个对象与其父对象() {
        let dir = TempDir::new("meta");
        let root = dir.0.join("share");
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("sub").join("clip.webm"), "12345").unwrap();
        let shared = mount("m1", "media", &root);
        let id = object_id("m1", "sub/clip.webm");
        let result = browse(std::slice::from_ref(&shared), &id, false, 0, 0).unwrap();
        assert_eq!(result.total, 1);
        let item = &result.children[0];
        assert_eq!(item.parent_id, object_id("m1", "sub"));
        assert_eq!(
            item.kind,
            ChildKind::Item {
                media: media_type("clip.webm").unwrap(),
                size: 5,
            }
        );
    }

    #[test]
    fn 未共享的目录与越界路径都不可见() {
        let dir = TempDir::new("deny");
        let root = dir.0.join("share");
        fs::create_dir_all(&root).unwrap();
        fs::write(dir.0.join("secret.mp4"), "x").unwrap();
        let shared = mount("m1", "media", &root);
        // 未出现在列表中的目录 id 不能被浏览。
        assert!(
            browse(
                std::slice::from_ref(&shared),
                &object_id("other", ""),
                true,
                0,
                0
            )
            .is_none()
        );
        // 通过 .. 或符号链接跳出共享目录的路径不能解析。
        assert!(resolve(&root, "../secret.mp4").is_none());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.0.join("secret.mp4"), root.join("link.mp4")).unwrap();
            assert!(
                resolve(&root, "link.mp4").is_none(),
                "指向共享目录之外的符号链接应被拒绝"
            );
        }
    }
}

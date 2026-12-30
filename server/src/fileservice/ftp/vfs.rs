//! FTP 虚拟文件系统：把共享目录映射为 FTP 的顶层目录。
//!
//! 目录布局（客户端视角）：
//! - `/` 为根，列出当前用户有授权的共享目录，根下不能建文件、不能上传；
//! - `/{共享目录名}/...` 映射到本地目录，读写权限由该用户对此目录的授权决定。
//!
//! 安全约定：
//! - 路径先按组件规范化，`..` 只会回退到根，不会越出共享目录；
//! - 每次操作都从管理器重新读取用户授权，因此在页面上撤销授权后，已登录的会话立即失效；
//! - 不支持符号链接的创建命令；若管理员在共享目录里自行放置指向外部的符号链接，
//!   本实现会跟随它（与 WebDAV 行为一致），请只在共享目录中放置可信内容。

use std::fmt::{self, Debug, Formatter};
use std::io::{self, SeekFrom};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use tokio::fs::{self, File, OpenOptions};
use tokio::io::{AsyncRead, AsyncSeekExt};
use unftp_core::storage::{Error, ErrorKind, FEATURE_RESTART, Fileinfo, Metadata, Result, StorageBackend};

use super::auth::FtpUser;
use crate::fileservice::manager::{FileServiceManager, MountAccess};

/// FTP 虚拟文件系统，每个会话一个实例，共享同一个管理器。
pub struct FtpVfs {
    /// 管理器，用于读取共享目录与用户授权。
    manager: Arc<FileServiceManager>,
}

impl FtpVfs {
    /// 创建虚拟文件系统实例。
    pub fn new(manager: Arc<FileServiceManager>) -> Self {
        Self { manager }
    }

    /// 取得用户当前的授权目录。用户被删除后返回权限错误，已登录会话随之失效。
    fn accessible(&self, user: &FtpUser) -> Result<Vec<MountAccess>> {
        self.manager
            .resolve_ftp_mounts(&user.username)
            .ok_or_else(|| Error::new(ErrorKind::PermissionDenied, "用户不存在或已被删除"))
    }

    /// 把客户端路径解析为位置：根目录，或某个共享目录内的本地路径。
    fn locate<P: AsRef<Path>>(&self, user: &FtpUser, path: P) -> Result<Location> {
        let segments = segments(path.as_ref())?;
        let Some((first, rest)) = segments.split_first() else {
            return Ok(Location::Root);
        };
        let mounts = self.accessible(user)?;
        let access = mounts
            .into_iter()
            .find(|mount| &mount.name == first)
            .ok_or_else(|| Error::new(ErrorKind::PermanentFileNotAvailable, "共享目录不存在或无权访问"))?;
        let mut local = access.path.clone();
        for segment in rest {
            local.push(segment);
        }
        Ok(Location::Inside {
            mount: access,
            local,
        })
    }
}

impl Debug for FtpVfs {
    /// 不输出管理器内容，避免日志里出现用户与密码哈希。
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str("FtpVfs")
    }
}

/// 解析结果：根目录，或某个共享目录内的位置。
enum Location {
    /// 虚拟根目录，只列出共享目录。
    Root,
    /// 共享目录内的位置。
    Inside {
        /// 所属共享目录及当前用户的权限。
        mount: MountAccess,
        /// 对应的本地完整路径。
        local: PathBuf,
    },
}

/// 目录与文件的元数据。
#[derive(Debug, Clone)]
pub struct VfsMetadata {
    /// 字节数，目录为 0。
    len: u64,
    /// 是否为目录。
    is_dir: bool,
    /// 修改时间。
    modified: SystemTime,
}

impl VfsMetadata {
    /// 虚拟根目录与共享目录的元数据：目录，修改时间取当前时间。
    fn directory() -> Self {
        Self {
            len: 0,
            is_dir: true,
            modified: SystemTime::now(),
        }
    }

    /// 由本地文件元数据转换。无法读取修改时间时使用 Unix 纪元，避免整条列表失败。
    fn from_std(meta: &std::fs::Metadata) -> Self {
        Self {
            len: meta.len(),
            is_dir: meta.is_dir(),
            modified: meta.modified().unwrap_or(UNIX_EPOCH),
        }
    }
}

impl Metadata for VfsMetadata {
    fn len(&self) -> u64 {
        self.len
    }

    fn is_dir(&self) -> bool {
        self.is_dir
    }

    fn is_file(&self) -> bool {
        !self.is_dir
    }

    /// 不创建也不报告符号链接，统一视为普通文件或目录。
    fn is_symlink(&self) -> bool {
        false
    }

    fn modified(&self) -> Result<SystemTime> {
        Ok(self.modified)
    }

    /// 不向客户端暴露本地用户与组信息。
    fn gid(&self) -> u32 {
        0
    }

    fn uid(&self) -> u32 {
        0
    }
}

#[async_trait]
impl StorageBackend<FtpUser> for FtpVfs {
    type Metadata = VfsMetadata;

    /// 声明支持断点续传（REST），下载与上传都会按偏移定位。
    fn supported_features(&self) -> u32 {
        FEATURE_RESTART
    }

    async fn metadata<P: AsRef<Path> + Send + Debug>(&self, user: &FtpUser, path: P) -> Result<Self::Metadata> {
        match self.locate(user, &path)? {
            Location::Root => Ok(VfsMetadata::directory()),
            Location::Inside { local, .. } => fs::metadata(&local).await.map(|m| VfsMetadata::from_std(&m)).map_err(map_io),
        }
    }

    async fn list<P: AsRef<Path> + Send + Debug>(
        &self,
        user: &FtpUser,
        path: P,
    ) -> Result<Vec<Fileinfo<PathBuf, Self::Metadata>>> {
        let base = path.as_ref().to_path_buf();
        match self.locate(user, &path)? {
            Location::Root => Ok(self
                .accessible(user)?
                .into_iter()
                .map(|mount| Fileinfo {
                    path: PathBuf::from("/").join(&mount.name),
                    metadata: VfsMetadata::directory(),
                })
                .collect()),
            Location::Inside { local, .. } => {
                let mut entries = fs::read_dir(&local).await.map_err(map_io)?;
                let mut result = Vec::new();
                while let Some(entry) = entries.next_entry().await.map_err(map_io)? {
                    let meta = entry.metadata().await.map_err(map_io)?;
                    result.push(Fileinfo {
                        path: base.join(entry.file_name()),
                        metadata: VfsMetadata::from_std(&meta),
                    });
                }
                Ok(result)
            }
        }
    }

    async fn get<P: AsRef<Path> + Send + Debug>(
        &self,
        user: &FtpUser,
        path: P,
        start_pos: u64,
    ) -> Result<Box<dyn AsyncRead + Send + Sync + Unpin>> {
        match self.locate(user, &path)? {
            Location::Root => Err(Error::new(ErrorKind::PermanentFileNotAvailable, "根目录不能直接下载")),
            Location::Inside { local, .. } => {
                let meta = fs::metadata(&local).await.map_err(map_io)?;
                if meta.is_dir() {
                    return Err(Error::new(ErrorKind::PermanentFileNotAvailable, "不能下载目录"));
                }
                let mut file = File::open(&local).await.map_err(map_io)?;
                if start_pos > 0 {
                    file.seek(SeekFrom::Start(start_pos)).await.map_err(map_io)?;
                }
                Ok(Box::new(file))
            }
        }
    }

    async fn put<P: AsRef<Path> + Send + Debug, R: AsyncRead + Send + Sync + Unpin + 'static>(
        &self,
        user: &FtpUser,
        mut input: R,
        path: P,
        start_pos: u64,
    ) -> Result<u64> {
        let local = writable_local(self.locate(user, &path)?)?;
        // 从头上传时截断旧文件；断点续传时保留已有内容并从偏移处写入。
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(start_pos == 0)
            .open(&local)
            .await
            .map_err(map_io)?;
        if start_pos > 0 {
            file.seek(SeekFrom::Start(start_pos)).await.map_err(map_io)?;
        }
        let written = tokio::io::copy(&mut input, &mut file).await.map_err(map_io)?;
        Ok(written)
    }

    async fn del<P: AsRef<Path> + Send + Debug>(&self, user: &FtpUser, path: P) -> Result<()> {
        let local = writable_local(self.locate(user, &path)?)?;
        let meta = fs::metadata(&local).await.map_err(map_io)?;
        if meta.is_dir() {
            return Err(Error::new(ErrorKind::PermanentFileNotAvailable, "DELE 不能删除目录，请使用 RMD"));
        }
        fs::remove_file(&local).await.map_err(map_io)
    }

    async fn mkd<P: AsRef<Path> + Send + Debug>(&self, user: &FtpUser, path: P) -> Result<()> {
        let local = writable_local(self.locate(user, &path)?)?;
        fs::create_dir(&local).await.map_err(map_io)
    }

    /// 只能在同一个共享目录内重命名，跨目录移动会被拒绝。
    async fn rename<P: AsRef<Path> + Send + Debug>(&self, user: &FtpUser, from: P, to: P) -> Result<()> {
        let from_location = self.locate(user, &from)?;
        let to_location = self.locate(user, &to)?;
        let (Location::Inside { mount: from_mount, .. }, Location::Inside { mount: to_mount, .. }) =
            (&from_location, &to_location)
        else {
            return Err(Error::new(ErrorKind::PermissionDenied, "根目录下不能重命名"));
        };
        if from_mount.name != to_mount.name {
            return Err(Error::new(ErrorKind::PermissionDenied, "不能跨共享目录移动"));
        }
        let from_local = writable_local(from_location)?;
        let to_local = writable_local(to_location)?;
        fs::rename(&from_local, &to_local).await.map_err(map_io)
    }

    async fn rmd<P: AsRef<Path> + Send + Debug>(&self, user: &FtpUser, path: P) -> Result<()> {
        let local = writable_local(self.locate(user, &path)?)?;
        fs::remove_dir(&local).await.map_err(map_io)
    }

    /// 切换目录前确认目标存在且是目录；根目录总是可以进入。
    async fn cwd<P: AsRef<Path> + Send + Debug>(&self, user: &FtpUser, path: P) -> Result<()> {
        match self.locate(user, &path)? {
            Location::Root => Ok(()),
            Location::Inside { local, .. } => {
                let meta = fs::metadata(&local).await.map_err(map_io)?;
                if meta.is_dir() {
                    Ok(())
                } else {
                    Err(Error::new(ErrorKind::PermanentDirectoryNotAvailable, "不是目录"))
                }
            }
        }
    }
}

/// 要求位置位于某个可写共享目录内，返回其本地路径；根目录与只读目录返回权限错误。
fn writable_local(location: Location) -> Result<PathBuf> {
    match location {
        Location::Root => Err(Error::new(ErrorKind::PermissionDenied, "根目录下不能执行此操作")),
        Location::Inside { mount, local } => {
            if mount.writable {
                Ok(local)
            } else {
                Err(Error::new(ErrorKind::PermissionDenied, "该共享目录为只读"))
            }
        }
    }
}

/// 把路径拆成组件列表：忽略根与当前目录标记，`..` 回退一级，回退到根后保持在根。
fn segments(path: &Path) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for component in path.components() {
        match component {
            Component::RootDir | Component::CurDir | Component::Prefix(_) => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(name) => {
                let text = name
                    .to_str()
                    .ok_or_else(|| Error::new(ErrorKind::PermanentFileNotAvailable, "文件名不是有效的 UTF-8"))?;
                out.push(text.to_string());
            }
        }
    }
    Ok(out)
}

/// 把 io 错误映射为 FTP 回复类别：找不到为永久不可用，无权限为权限拒绝，其余为本地错误。
fn map_io(err: io::Error) -> Error {
    let kind = match err.kind() {
        io::ErrorKind::NotFound => ErrorKind::PermanentFileNotAvailable,
        io::ErrorKind::PermissionDenied => ErrorKind::PermissionDenied,
        io::ErrorKind::AlreadyExists => ErrorKind::PermanentFileNotAvailable,
        _ => ErrorKind::LocalError,
    };
    Error::new(kind, err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 路径规范化不会越出根目录() {
        let parts = segments(Path::new("/media/../../etc/passwd")).unwrap();
        assert_eq!(parts, vec!["etc".to_string(), "passwd".to_string()]);
        assert!(segments(Path::new("/../..")).unwrap().is_empty());
        assert_eq!(segments(Path::new("/a/./b")).unwrap(), vec!["a".to_string(), "b".to_string()]);
    }

    #[test]
    fn 只读位置不能取得写路径() {
        let location = Location::Inside {
            mount: MountAccess {
                name: "media".to_string(),
                path: PathBuf::from("/tmp"),
                writable: false,
            },
            local: PathBuf::from("/tmp/a"),
        };
        assert!(writable_local(location).is_err());
        assert!(writable_local(Location::Root).is_err());
    }
}

#[cfg(test)]
mod backend_tests {
    use super::*;

    use std::path::PathBuf;

    use unftp_core::auth::{Authenticator, Credentials, Principal};

    use super::super::auth::FtpAuthenticator;
    use crate::config::ConfigStore;
    use crate::fileservice::model::Grant;

    /// 临时目录：测试结束后删除。
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("webstudio-ftp-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("创建临时目录");
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// 构造：media 只读、shared 可写；alice 同时有两者，bob 只有 media。
    fn setup(tag: &str) -> (TempDir, Arc<FileServiceManager>, FtpVfs) {
        let dir = TempDir::new(tag);
        let media = dir.0.join("media");
        let shared = dir.0.join("shared");
        std::fs::create_dir_all(media.join("sub")).unwrap();
        std::fs::create_dir_all(&shared).unwrap();
        std::fs::write(media.join("hello.txt"), "hello").unwrap();
        let manager = Arc::new(FileServiceManager::load(ConfigStore::new(dir.0.join("config"))).unwrap());
        let media_mount = manager.create_mount("media", media.to_str().unwrap()).unwrap();
        let shared_mount = manager.create_mount("shared", shared.to_str().unwrap()).unwrap();
        manager
            .create_user(
                "alice",
                "secret123",
                &[
                    Grant {
                        mount_id: media_mount.id.clone(),
                        writable: false,
                    },
                    Grant {
                        mount_id: shared_mount.id,
                        writable: true,
                    },
                ],
            )
            .unwrap();
        manager
            .create_user(
                "bob",
                "secret456",
                &[Grant {
                    mount_id: media_mount.id,
                    writable: false,
                }],
            )
            .unwrap();
        let vfs = FtpVfs::new(manager.clone());
        (dir, manager, vfs)
    }

    fn user(name: &str) -> FtpUser {
        FtpUser {
            username: name.to_string(),
        }
    }

    #[tokio::test]
    async fn 根目录只列出用户有授权的共享目录() {
        let (_dir, _manager, vfs) = setup("root-list");
        let bob = vfs.list(&user("bob"), "/").await.unwrap();
        let names: Vec<String> = bob.iter().map(|info| info.path.to_string_lossy().to_string()).collect();
        assert_eq!(names, vec!["/media".to_string()]);
    }

    #[tokio::test]
    async fn 只读目录可以下载但不能上传() {
        let (dir, _manager, vfs) = setup("ro");
        let mut reader = vfs.get(&user("alice"), "/media/hello.txt", 0).await.unwrap();
        let mut text = String::new();
        tokio::io::AsyncReadExt::read_to_string(&mut reader, &mut text).await.unwrap();
        assert_eq!(text, "hello");

        let denied = vfs.put(&user("alice"), &b"x"[..], "/media/new.txt", 0).await;
        assert!(matches!(denied, Err(ref e) if e.kind() == ErrorKind::PermissionDenied), "只读目录应拒绝上传");
        assert!(!dir.0.join("media").join("new.txt").exists());
    }

    #[tokio::test]
    async fn 可写目录可以上传与删除() {
        let (dir, _manager, vfs) = setup("rw");
        let written = vfs.put(&user("alice"), &b"uploaded"[..], "/shared/up.txt", 0).await.unwrap();
        assert_eq!(written, 8);
        assert_eq!(std::fs::read_to_string(dir.0.join("shared").join("up.txt")).unwrap(), "uploaded");
        vfs.del(&user("alice"), "/shared/up.txt").await.unwrap();
        assert!(!dir.0.join("shared").join("up.txt").exists());
    }

    #[tokio::test]
    async fn 根目录与无授权目录不能写入或进入() {
        let (_dir, _manager, vfs) = setup("deny");
        assert!(vfs.mkd(&user("alice"), "/newdir").await.is_err(), "根目录不能新建目录");
        assert!(vfs.cwd(&user("bob"), "/shared").await.is_err(), "bob 无权进入 shared");
        assert!(vfs.cwd(&user("alice"), "/").await.is_ok());
    }

    #[tokio::test]
    async fn 路径穿越被限制在共享目录内() {
        let (dir, _manager, vfs) = setup("traversal");
        std::fs::write(dir.0.join("secret.txt"), "top-secret").unwrap();
        // `..` 回退到根后仍在虚拟根下，因此读取不到共享目录之外的 secret.txt。
        let result = vfs.get(&user("alice"), "/media/../../secret.txt", 0).await;
        assert!(result.is_err(), "不应读取到共享目录之外的文件");
    }

    #[tokio::test]
    async fn 撤销授权后已登录用户立即失去访问() {
        let (_dir, manager, vfs) = setup("revoke");
        assert!(vfs.list(&user("bob"), "/media").await.is_ok());
        manager.delete_user(&manager.find_user("bob").unwrap().id).unwrap();
        assert!(vfs.list(&user("bob"), "/").await.is_err(), "用户删除后不应再访问");
    }

    #[tokio::test]
    async fn 密码错误与匿名登录都被拒绝() {
        let (_dir, manager, _vfs) = setup("auth");
        let authenticator = FtpAuthenticator::new(manager);
        let wrong = Credentials {
            password: Some("wrong".to_string()),
            certificate_chain: None,
            source_ip: "127.0.0.1".parse().unwrap(),
            command_channel_security: unftp_core::auth::ChannelEncryptionState::Plaintext,
        };
        assert!(authenticator.authenticate("alice", &wrong).await.is_err());
        let anonymous = Credentials {
            password: None,
            ..wrong.clone()
        };
        assert!(authenticator.authenticate("alice", &anonymous).await.is_err());
        let right = Credentials {
            password: Some("secret123".to_string()),
            ..wrong
        };
        let principal: Principal = authenticator.authenticate("alice", &right).await.unwrap();
        assert_eq!(principal.username, "alice");
    }
}

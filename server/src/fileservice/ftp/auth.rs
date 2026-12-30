//! FTP 认证：文件服务的独立用户名与密码。
//!
//! 认证失败统一返回“密码错误”，不区分用户不存在，避免通过登录结果枚举用户名。
//! 用户的授权不在登录时固化，而是由虚拟文件系统在每次操作时从管理器读取。

use std::fmt::{self, Debug, Display, Formatter};
use std::sync::Arc;

use async_trait::async_trait;
use unftp_core::auth::{
    AuthenticationError, Authenticator, Credentials, Principal, UserDetail, UserDetailError, UserDetailProvider,
};

use crate::auth::verify_password;
use crate::fileservice::manager::FileServiceManager;

/// 登录后的 FTP 用户，只保存用户名；授权由虚拟文件系统按需查询。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FtpUser {
    /// 登录用户名。
    pub username: String,
}

impl Display for FtpUser {
    /// 显示用户名，供 libunftp 日志使用。
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(&self.username)
    }
}

impl UserDetail for FtpUser {}

/// 用户名密码认证器，校验 argon2id 哈希。
pub struct FtpAuthenticator {
    /// 管理器，用于读取用户与密码哈希。
    manager: Arc<FileServiceManager>,
}

impl Debug for FtpAuthenticator {
    /// 不输出管理器内容。
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str("FtpAuthenticator")
    }
}

impl FtpAuthenticator {
    /// 创建认证器。
    pub fn new(manager: Arc<FileServiceManager>) -> Self {
        Self { manager }
    }
}

#[async_trait]
impl Authenticator for FtpAuthenticator {
    /// 校验用户名与密码。匿名登录（没有密码）直接拒绝。
    async fn authenticate(&self, username: &str, creds: &Credentials) -> Result<Principal, AuthenticationError> {
        let password = creds.password.clone().ok_or(AuthenticationError::BadPassword)?;
        let hash = self
            .manager
            .find_user(username)
            .map(|user| user.password_hash)
            .ok_or(AuthenticationError::BadPassword)?;
        let verified = tokio::task::spawn_blocking(move || verify_password(&password, &hash).unwrap_or(false))
            .await
            .unwrap_or(false);
        if verified {
            Ok(Principal {
                username: username.to_string(),
            })
        } else {
            Err(AuthenticationError::BadPassword)
        }
    }

    fn name(&self) -> &str {
        "webstudio-fileservice"
    }
}

/// 把认证通过的 [`Principal`] 转换为 [`FtpUser`]。
#[derive(Debug)]
pub struct FtpUserProvider;

#[async_trait]
impl UserDetailProvider for FtpUserProvider {
    type User = FtpUser;

    async fn provide_user_detail(&self, principal: &Principal) -> Result<FtpUser, UserDetailError> {
        Ok(FtpUser {
            username: principal.username.clone(),
        })
    }
}

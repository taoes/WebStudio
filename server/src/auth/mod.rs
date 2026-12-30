//! 登录授权：默认账号 `admin` / `admin`，使用 JWT 保持登录态。
//!
//! 持久化文件为配置目录下的 `auth.toml`，结构如下：
//!
//! ```toml
//! [account]
//! username = "admin"
//! password_hash = "$argon2id$..."   # argon2id 哈希，PHC 字符串内含随机盐，不保存明文
//!
//! [jwt]
//! secret = "..."                    # JWT 签名密钥，首次启动随机生成
//!
//! [session]
//! token = "..."                     # 当前唯一有效的 token，空串表示未登录
//! ```
//!
//! 单会话策略：`session.token` 只保存一个值。每次登录都会覆盖它，因此旧 token 立即失效；
//! 登出会清空它。校验 token 时既要签名与过期时间有效，也必须与 `session.token` 相等。

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use argon2::Argon2;
use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier, generate_salt};
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use toml::Value;

use crate::config::{ConfigError, ConfigModule, ConfigStore};

/// 首次启动时创建的默认用户名。
pub const DEFAULT_USERNAME: &str = "admin";
/// 首次启动时创建的默认密码（仅以哈希形式保存）。
pub const DEFAULT_PASSWORD: &str = "admin";
/// token 有效期：12 小时。过期后即使签名有效也会被拒绝。
const TOKEN_TTL_SECS: u64 = 12 * 60 * 60;
/// JWT 签名密钥的随机字节数，即 32 字节（以 64 位十六进制字符串保存）。
const JWT_SECRET_CHUNKS: usize = 2;
/// jti（token 唯一标识）的随机字节数。
const JTI_CHUNKS: usize = 1;
/// 新密码的最少字符数（按 Unicode 字符计）。
pub const MIN_PASSWORD_LEN: usize = 6;
/// 新密码的最多字符数，防止超长输入拖慢 argon2 哈希。
pub const MAX_PASSWORD_LEN: usize = 128;

/// auth.toml 中的段与键。
const SECTION_ACCOUNT: &str = "account";
const KEY_USERNAME: &str = "username";
const KEY_PASSWORD_HASH: &str = "password_hash";
const SECTION_JWT: &str = "jwt";
const KEY_SECRET: &str = "secret";
const SECTION_SESSION: &str = "session";
const KEY_TOKEN: &str = "token";

/// 授权相关的错误。
#[derive(Debug, Error)]
pub enum AuthError {
    /// 用户名或密码不正确。登录失败时统一返回该错误，不区分具体原因。
    #[error("用户名或密码错误")]
    InvalidCredentials,

    /// token 缺失、签名无效、已过期，或已被更新的登录替换。
    #[error("未登录或登录已失效")]
    Unauthorized,

    /// auth.toml 只有部分字段，视为文件被改坏，拒绝擅自覆盖。
    #[error("auth.toml 缺少必要字段: {path}（清空 username 可重置为默认账号）")]
    Incomplete {
        /// 出错的配置文件路径。
        path: PathBuf,
    },

    /// 底层配置读写失败。
    #[error(transparent)]
    Config(#[from] ConfigError),

    /// 密码哈希计算或解析失败。
    #[error("密码哈希处理失败: {0}")]
    Hash(String),

    /// JWT 签发失败。
    #[error("令牌签发失败: {0}")]
    Token(#[from] jsonwebtoken::errors::Error),

    /// 修改密码时提供的原密码不正确。
    #[error("原密码错误")]
    WrongOldPassword,

    /// 新密码不符合要求（长度、空白、与原密码相同等），消息即为给用户的提示。
    #[error("{0}")]
    InvalidNewPassword(String),
}

/// JWT 的载荷。
#[derive(Debug, Serialize, Deserialize)]
struct Claims {
    /// 登录用户名。
    sub: String,
    /// 签发时间（Unix 秒）。
    iat: u64,
    /// 过期时间（Unix 秒）。
    exp: u64,
    /// token 唯一标识，保证每次登录签发的 token 都不同。
    jti: String,
}

/// 授权服务，封装账号校验、token 签发与校验。
///
/// 所有状态都保存在 `auth.toml` 中，服务本身不缓存，因此多次实例化读到的是同一份状态。
#[derive(Debug)]
pub struct AuthService {
    /// 底层配置存储，`auth.toml` 位于其配置目录下。
    store: ConfigStore,
}

impl AuthService {
    /// 以给定的配置存储创建授权服务。
    pub fn new(store: ConfigStore) -> Self {
        Self { store }
    }

    /// 首次启动时初始化：若 `username` 为空，则写入默认账号、密码哈希与 JWT 密钥。
    ///
    /// 返回 `true` 表示本次新建了默认账号。写入顺序是先哈希与密钥、最后写用户名，
    /// 因此中途崩溃只会留下“用户名为空”的状态，下次启动会重新初始化，不会留下半成品。
    pub fn ensure_initialized(&self) -> Result<bool, AuthError> {
        let username = self.read_string(SECTION_ACCOUNT, KEY_USERNAME)?;
        if !username.is_empty() {
            // 已初始化：不做任何写入；字段缺失会在登录时报 Incomplete，不擅自覆盖用户文件。
            return Ok(false);
        }

        let password_hash = hash_password(DEFAULT_PASSWORD)?;
        let secret = random_hex(JWT_SECRET_CHUNKS);
        self.store.set(
            ConfigModule::Auth,
            SECTION_ACCOUNT,
            &[KEY_PASSWORD_HASH],
            Value::String(password_hash),
        )?;
        self.store.set(
            ConfigModule::Auth,
            SECTION_JWT,
            &[KEY_SECRET],
            Value::String(secret),
        )?;
        self.store.set(
            ConfigModule::Auth,
            SECTION_SESSION,
            &[KEY_TOKEN],
            Value::String(String::new()),
        )?;
        self.store.set(
            ConfigModule::Auth,
            SECTION_ACCOUNT,
            &[KEY_USERNAME],
            Value::String(DEFAULT_USERNAME.to_string()),
        )?;

        restrict_permissions(&self.store.path_of(ConfigModule::Auth))?;
        Ok(true)
    }

    /// 校验用户名与密码，成功则签发新 token，并替换掉之前的唯一有效 token。
    ///
    /// 用户名或密码错误返回 [`AuthError::InvalidCredentials`]。
    pub fn login(&self, username: &str, password: &str) -> Result<String, AuthError> {
        let (stored_username, stored_hash) = self.load_account()?;
        // 用户名比较也用恒定时间比较，避免通过耗时推断用户名前缀。
        let username_ok = constant_time_eq(&stored_username, username);
        let password_ok = verify_password(password, &stored_hash)?;
        if !(username_ok && password_ok) {
            return Err(AuthError::InvalidCredentials);
        }

        let secret = self.load_secret()?;
        let now = now_secs();
        let claims = Claims {
            sub: stored_username,
            iat: now,
            exp: now + TOKEN_TTL_SECS,
            jti: random_hex(JTI_CHUNKS),
        };
        let token = encode_token(&claims, &secret)?;

        // 覆盖旧 token：之前登录的客户端会在下一次校验时被判定为失效。
        self.store.set(
            ConfigModule::Auth,
            SECTION_SESSION,
            &[KEY_TOKEN],
            Value::String(token.clone()),
        )?;
        Ok(token)
    }

    /// 校验 token，成功返回登录用户名。
    ///
    /// 要求同时满足：签名有效、未过期、且与当前唯一有效的 token 相同。
    pub fn verify_token(&self, token: &str) -> Result<String, AuthError> {
        if token.is_empty() {
            return Err(AuthError::Unauthorized);
        }
        let secret = self.load_secret()?;
        let claims = decode_token(token, &secret)?;

        let current = self.read_string(SECTION_SESSION, KEY_TOKEN)?;
        if current.is_empty() || !constant_time_eq(&current, token) {
            return Err(AuthError::Unauthorized);
        }
        Ok(claims.sub)
    }

    /// 登出：token 必须是当前有效的 token，校验通过后清空会话。
    pub fn logout(&self, token: &str) -> Result<(), AuthError> {
        self.verify_token(token)?;
        self.store.set(
            ConfigModule::Auth,
            SECTION_SESSION,
            &[KEY_TOKEN],
            Value::String(String::new()),
        )?;
        Ok(())
    }

    /// 修改密码：需要有效的登录态，并校验原密码。
    ///
    /// 成功后保存新密码的哈希，并清空会话，因此调用方持有的当前 token 也会失效，
    /// 需要用新密码重新登录。这样即使旧会话被他人持有，改密后也会被踢出。
    pub fn change_password(&self, token: &str, old_password: &str, new_password: &str) -> Result<(), AuthError> {
        // 先确认登录态，未登录时不泄露任何账号信息。
        let username = self.verify_token(token)?;
        validate_new_password(new_password)?;

        let (stored_username, stored_hash) = self.load_account()?;
        let username_matches = constant_time_eq(&stored_username, &username);
        let old_matches = verify_password(old_password, &stored_hash)?;
        if !(username_matches && old_matches) {
            return Err(AuthError::WrongOldPassword);
        }
        if new_password == old_password {
            return Err(AuthError::InvalidNewPassword("新密码不能与原密码相同".to_string()));
        }

        let new_hash = hash_password(new_password)?;
        self.store.set(
            ConfigModule::Auth,
            SECTION_ACCOUNT,
            &[KEY_PASSWORD_HASH],
            Value::String(new_hash),
        )?;
        // 清空会话：改密后当前 token（以及此前所有 token）都不再有效。
        self.store.set(
            ConfigModule::Auth,
            SECTION_SESSION,
            &[KEY_TOKEN],
            Value::String(String::new()),
        )?;
        Ok(())
    }

    /// 读取账号的用户名与密码哈希，任一缺失都视为文件不完整。
    fn load_account(&self) -> Result<(String, String), AuthError> {
        let username = self.read_string(SECTION_ACCOUNT, KEY_USERNAME)?;
        let password_hash = self.read_string(SECTION_ACCOUNT, KEY_PASSWORD_HASH)?;
        if username.is_empty() || password_hash.is_empty() {
            return Err(self.incomplete());
        }
        Ok((username, password_hash))
    }

    /// 读取 JWT 签名密钥，缺失视为文件不完整。
    fn load_secret(&self) -> Result<String, AuthError> {
        let secret = self.read_string(SECTION_JWT, KEY_SECRET)?;
        if secret.is_empty() {
            return Err(self.incomplete());
        }
        Ok(secret)
    }

    /// 读取一个字符串键，不存在时返回空串；类型不是字符串则视为文件不完整。
    fn read_string(&self, section: &str, key: &str) -> Result<String, AuthError> {
        match self.store.get(
            ConfigModule::Auth,
            section,
            &[key],
            Value::String(String::new()),
        )? {
            Value::String(text) => Ok(text),
            _ => Err(self.incomplete()),
        }
    }

    /// 构造“文件不完整”错误，携带配置文件路径便于排查。
    fn incomplete(&self) -> AuthError {
        AuthError::Incomplete {
            path: self.store.path_of(ConfigModule::Auth),
        }
    }
}

/// 校验新密码：不能为空白，长度需在 [`MIN_PASSWORD_LEN`, `MAX_PASSWORD_LEN`] 之间。
fn validate_new_password(password: &str) -> Result<(), AuthError> {
    if password.trim().is_empty() {
        return Err(AuthError::InvalidNewPassword("新密码不能为空白".to_string()));
    }
    let len = password.chars().count();
    if len < MIN_PASSWORD_LEN {
        return Err(AuthError::InvalidNewPassword(format!("新密码至少 {MIN_PASSWORD_LEN} 位")));
    }
    if len > MAX_PASSWORD_LEN {
        return Err(AuthError::InvalidNewPassword(format!("新密码不能超过 {MAX_PASSWORD_LEN} 位")));
    }
    Ok(())
}

/// 使用 argon2id 对密码加盐哈希。盐由 `argon2` 内部用系统随机源生成，并写入 PHC 字符串。
pub(crate) fn hash_password(password: &str) -> Result<String, AuthError> {
    Argon2::default()
        .hash_password(password.as_bytes())
        .map(|hash| hash.to_string())
        .map_err(|err| AuthError::Hash(err.to_string()))
}

/// 校验密码。存储的哈希无法解析时返回错误而不是 false，便于发现损坏的配置。
pub(crate) fn verify_password(password: &str, stored_hash: &str) -> Result<bool, AuthError> {
    let parsed = PasswordHash::new(stored_hash).map_err(|err| AuthError::Hash(err.to_string()))?;
    Ok(Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok())
}

/// 使用 HS256 签发 token。密钥字符串的字节即为 HMAC 密钥。
fn encode_token(claims: &Claims, secret: &str) -> Result<String, AuthError> {
    let key = EncodingKey::from_secret(secret.as_bytes());
    Ok(jsonwebtoken::encode(&Header::new(Algorithm::HS256), claims, &key)?)
}

/// 校验 token 的签名与过期时间（HS256），返回载荷。
fn decode_token(token: &str, secret: &str) -> Result<Claims, AuthError> {
    let key = DecodingKey::from_secret(secret.as_bytes());
    let validation = Validation::new(Algorithm::HS256);
    jsonwebtoken::decode::<Claims>(token, &key, &validation)
        .map(|data| data.claims)
        .map_err(|_| AuthError::Unauthorized)
}

/// 生成 `chunks * 16` 字节的随机数并转为十六进制字符串。
pub(crate) fn random_hex(chunks: usize) -> String {
    (0..chunks)
        .flat_map(|_| generate_salt())
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// 当前 Unix 时间（秒）。系统时钟早于 1970 年时返回 0，此时签发的 token 会立即过期。
fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

/// 恒定时间比较两个字符串，避免通过比较耗时逐字节推断 token 内容。
/// 长度不同时直接返回 false，长度本身不是秘密。
fn constant_time_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// 把 auth.toml 设为仅所有者可读写（0600），因为其中包含 JWT 密钥与会话 token。
#[cfg(unix)]
fn restrict_permissions(path: &std::path::Path) -> Result<(), AuthError> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600)).map_err(|source| {
        AuthError::Config(ConfigError::Io {
            path: path.to_path_buf(),
            source,
        })
    })
}

/// 非 Unix 平台没有等价的权限位，这里不做处理。
#[cfg(not(unix))]
fn restrict_permissions(_path: &std::path::Path) -> Result<(), AuthError> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 每个测试使用独立的临时配置目录，结束时删除。
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("webstudio-auth-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).expect("创建临时目录");
            Self(dir)
        }

        fn service(&self) -> AuthService {
            AuthService::new(ConfigStore::new(&self.0))
        }

        fn auth_file(&self) -> PathBuf {
            self.0.join(ConfigModule::Auth.file_name())
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// 创建并初始化一个服务，返回 (临时目录, 服务)。
    fn initialized(tag: &str) -> (TempDir, AuthService) {
        let dir = TempDir::new(tag);
        let service = dir.service();
        assert!(service.ensure_initialized().unwrap());
        (dir, service)
    }

    #[test]
    fn 首次启动创建默认账号且只创建一次() {
        let (dir, service) = initialized("first");
        assert!(dir.auth_file().is_file());
        assert!(!service.ensure_initialized().unwrap(), "第二次不应重新初始化");
        let token = service.login(DEFAULT_USERNAME, DEFAULT_PASSWORD).unwrap();
        assert!(!token.is_empty());
    }

    #[test]
    fn 密码以加盐哈希保存不存明文() {
        let (dir, _service) = initialized("hash");
        let text = fs::read_to_string(dir.auth_file()).unwrap();
        assert!(text.contains("$argon2id$"), "应保存 argon2id 哈希: {text}");
        assert!(!text.contains("password = "), "不应出现明文密码字段");
        // 哈希行的值不应等于明文密码。
        let hash_line = text.lines().find(|line| line.starts_with("password_hash")).unwrap();
        assert!(!hash_line.contains("\"admin\""), "哈希字段不应是明文: {hash_line}");

        // 同一密码两次哈希的盐不同，结果也不同。
        let a = hash_password(DEFAULT_PASSWORD).unwrap();
        let b = hash_password(DEFAULT_PASSWORD).unwrap();
        assert_ne!(a, b);
    }

    #[test]
    fn 默认账号可以登录并校验_token() {
        let (_dir, service) = initialized("login");
        let token = service.login("admin", "admin").unwrap();
        assert_eq!(service.verify_token(&token).unwrap(), "admin");
    }

    #[test]
    fn 用户名或密码错误都返回_invalid_credentials() {
        let (_dir, service) = initialized("badcred");
        assert!(matches!(
            service.login("admin", "wrong"),
            Err(AuthError::InvalidCredentials)
        ));
        assert!(matches!(
            service.login("nobody", "admin"),
            Err(AuthError::InvalidCredentials)
        ));
    }

    #[test]
    fn 只保留一个有效_token_新登录使旧_token_失效() {
        let (_dir, service) = initialized("single");
        let first = service.login("admin", "admin").unwrap();
        let second = service.login("admin", "admin").unwrap();
        assert_ne!(first, second, "每次登录的 token 应当不同");

        assert!(matches!(service.verify_token(&first), Err(AuthError::Unauthorized)));
        assert_eq!(service.verify_token(&second).unwrap(), "admin");
    }

    #[test]
    fn 登出后_token_失效() {
        let (_dir, service) = initialized("logout");
        let token = service.login("admin", "admin").unwrap();
        service.logout(&token).unwrap();
        assert!(matches!(service.verify_token(&token), Err(AuthError::Unauthorized)));
        // 已登出的 token 再次登出也应失败。
        assert!(matches!(service.logout(&token), Err(AuthError::Unauthorized)));
    }

    #[test]
    fn 篡改或空_token_被拒绝() {
        let (_dir, service) = initialized("tamper");
        let token = service.login("admin", "admin").unwrap();
        let mut tampered = token.clone();
        tampered.push('x');
        assert!(matches!(service.verify_token(&tampered), Err(AuthError::Unauthorized)));
        assert!(matches!(service.verify_token(""), Err(AuthError::Unauthorized)));
        assert!(matches!(service.verify_token("not.a.jwt"), Err(AuthError::Unauthorized)));
    }

    #[test]
    fn 过期_token_即使签名有效也被拒绝() {
        let (_dir, service) = initialized("expired");
        let secret = service.load_secret().unwrap();
        let claims = Claims {
            sub: "admin".to_string(),
            iat: 1,
            exp: 2,
            jti: random_hex(JTI_CHUNKS),
        };
        let expired = encode_token(&claims, &secret).unwrap();
        // 直接把过期 token 设为当前会话，排除“会话不匹配”的因素，只验证过期检查。
        service
            .store
            .set(ConfigModule::Auth, SECTION_SESSION, &[KEY_TOKEN], Value::String(expired.clone()))
            .unwrap();
        assert!(matches!(service.verify_token(&expired), Err(AuthError::Unauthorized)));
    }

    #[test]
    fn 文件不完整时报错且不覆盖() {
        let dir = TempDir::new("partial");
        // 只写了用户名，缺少哈希与密钥。
        fs::write(dir.auth_file(), "[account]\nusername = \"admin\"\n").unwrap();
        let service = dir.service();
        assert!(matches!(
            service.login("admin", "admin"),
            Err(AuthError::Incomplete { .. })
        ));
        // 初始化不应覆盖已有用户名。
        assert!(!service.ensure_initialized().unwrap());
        assert_eq!(
            fs::read_to_string(dir.auth_file()).unwrap(),
            "[account]\nusername = \"admin\"\n"
        );
    }

    #[test]
    fn 损坏的哈希返回哈希错误而不是登录失败() {
        let dir = TempDir::new("badhash");
        fs::write(
            dir.auth_file(),
            "[account]\nusername = \"admin\"\npassword_hash = \"not-a-hash\"\n[jwt]\nsecret = \"abc\"\n",
        )
        .unwrap();
        let err = dir.service().login("admin", "admin").unwrap_err();
        assert!(matches!(err, AuthError::Hash(_)), "实际: {err}");
    }

    #[cfg(unix)]
    #[test]
    fn 初始化后文件权限为仅所有者可读写() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, _service) = initialized("perm");
        let mode = fs::metadata(dir.auth_file()).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    #[test]
    fn 修改密码后新密码可登录_旧密码失效() {
        let (_dir, service) = initialized("chpw-ok");
        let token = service.login("admin", "admin").unwrap();
        service.change_password(&token, "admin", "new-secret-1").unwrap();

        assert!(matches!(
            service.login("admin", "admin"),
            Err(AuthError::InvalidCredentials)
        ));
        assert!(service.login("admin", "new-secret-1").is_ok());
    }

    #[test]
    fn 修改密码后当前_token_失效() {
        let (_dir, service) = initialized("chpw-token");
        let token = service.login("admin", "admin").unwrap();
        service.change_password(&token, "admin", "new-secret-1").unwrap();
        assert!(matches!(service.verify_token(&token), Err(AuthError::Unauthorized)));
    }

    #[test]
    fn 原密码错误时拒绝且密码不变() {
        let (_dir, service) = initialized("chpw-wrongold");
        let token = service.login("admin", "admin").unwrap();
        assert!(matches!(
            service.change_password(&token, "not-admin", "new-secret-1"),
            Err(AuthError::WrongOldPassword)
        ));
        // 失败时不清空会话，原密码仍然有效。
        assert!(service.verify_token(&token).is_ok());
        assert!(service.login("admin", "admin").is_ok());
    }

    #[test]
    fn 未登录或_token_无效时不能修改密码() {
        let (_dir, service) = initialized("chpw-anon");
        assert!(matches!(
            service.change_password("bogus", "admin", "new-secret-1"),
            Err(AuthError::Unauthorized)
        ));
        assert!(matches!(
            service.change_password("", "admin", "new-secret-1"),
            Err(AuthError::Unauthorized)
        ));
        assert!(service.login("admin", "admin").is_ok(), "失败时密码不应被修改");
    }

    #[test]
    fn 新密码长度与内容校验() {
        let (_dir, service) = initialized("chpw-validate");
        let token = service.login("admin", "admin").unwrap();

        let too_short = "x".repeat(MIN_PASSWORD_LEN - 1);
        let too_long = "x".repeat(MAX_PASSWORD_LEN + 1);
        for bad in [too_short.as_str(), "      ", too_long.as_str()] {
            assert!(
                matches!(
                    service.change_password(&token, "admin", bad),
                    Err(AuthError::InvalidNewPassword(_))
                ),
                "应拒绝新密码: {bad:?}"
            );
        }
        assert!(service.login("admin", "admin").is_ok(), "校验失败时密码不应被修改");
    }

    #[test]
    fn 新密码不能与原密码相同() {
        let (_dir, service) = initialized("chpw-same");
        let token = service.login("admin", "admin").unwrap();
        service.change_password(&token, "admin", "same-pass-1").unwrap();

        let token = service.login("admin", "same-pass-1").unwrap();
        assert!(matches!(
            service.change_password(&token, "same-pass-1", "same-pass-1"),
            Err(AuthError::InvalidNewPassword(_))
        ));
    }

    #[test]
    fn 恒定时间比较结果正确() {
        assert!(constant_time_eq("abc", "abc"));
        assert!(!constant_time_eq("abc", "abd"));
        assert!(!constant_time_eq("abc", "ab"));
        assert!(constant_time_eq("", ""));
    }
}

//! 访问策略：根据访问模式与两个名单判断某个来源 IP 是否允许访问本服务。
//!
//! 策略对象不可变，修改设置时整体替换，请求处理时只读取，无需加锁。

use std::net::IpAddr;

use super::model::AccessMode;
use crate::netutil::ip_filter::{IpFilter, IpFilterMode};

/// 已解析的访问策略。
#[derive(Debug, Clone)]
pub struct AccessPolicy {
    /// 访问模式。
    mode: AccessMode,
    /// 白名单过滤器（白名单模式生效）。
    whitelist: IpFilter,
    /// 黑名单过滤器（黑名单模式生效）。
    blacklist: IpFilter,
}

impl AccessPolicy {
    /// 按模式与两个名单构造策略。名单条目非法时返回错误（调用方已规范化，正常不会出现）。
    pub fn build(mode: AccessMode, whitelist: &[String], blacklist: &[String]) -> Result<Self, String> {
        Ok(Self {
            mode,
            whitelist: IpFilter::new(IpFilterMode::Whitelist, whitelist)?,
            blacklist: IpFilter::new(IpFilterMode::Blacklist, blacklist)?,
        })
    }

    /// 是否启用了任何限制（模式不是关闭）。
    pub fn is_enabled(&self) -> bool {
        self.mode != AccessMode::Off
    }

    /// 判断来源 IP 是否允许访问。
    ///
    /// 回环地址（127.0.0.0/8、::1）始终放行：在本机上的管理员不会因为误配置被锁在外面，
    /// 也可以直接在本机修改配置恢复访问。
    pub fn allows(&self, ip: IpAddr) -> bool {
        let ip = ip.to_canonical();
        if ip.is_loopback() {
            return true;
        }
        match self.mode {
            AccessMode::Off => true,
            AccessMode::Whitelist => self.whitelist.allows(ip),
            AccessMode::Blacklist => self.blacklist.allows(ip),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    #[test]
    fn 关闭模式全部放行() {
        let policy = AccessPolicy::build(AccessMode::Off, &[], &list(&["1.2.3.4"])).unwrap();
        assert!(!policy.is_enabled());
        assert!(policy.allows("1.2.3.4".parse().unwrap()));
    }

    #[test]
    fn 白名单模式只放行名单内() {
        let policy = AccessPolicy::build(AccessMode::Whitelist, &list(&["10.0.0.0/8"]), &[]).unwrap();
        assert!(policy.allows("10.1.2.3".parse().unwrap()));
        assert!(!policy.allows("8.8.8.8".parse().unwrap()));
    }

    #[test]
    fn 黑名单模式只拒绝名单内() {
        let policy = AccessPolicy::build(AccessMode::Blacklist, &[], &list(&["8.8.8.8"])).unwrap();
        assert!(!policy.allows("8.8.8.8".parse().unwrap()));
        assert!(policy.allows("1.1.1.1".parse().unwrap()));
    }

    #[test]
    fn 回环地址始终放行() {
        let policy = AccessPolicy::build(AccessMode::Whitelist, &[], &[]).unwrap();
        assert!(policy.allows("127.0.0.1".parse().unwrap()));
        assert!(policy.allows("::1".parse().unwrap()));
        assert!(policy.allows("::ffff:127.0.0.1".parse().unwrap()));
        assert!(!policy.allows("192.168.1.2".parse().unwrap()));
    }

    #[test]
    fn 名单模式各自独立() {
        // 黑名单里的地址在白名单模式下仍需白名单放行
        let policy = AccessPolicy::build(AccessMode::Whitelist, &list(&["1.2.3.4"]), &list(&["5.6.7.8"])).unwrap();
        assert!(policy.allows("1.2.3.4".parse().unwrap()));
        assert!(!policy.allows("5.6.7.8".parse().unwrap()));
    }
}

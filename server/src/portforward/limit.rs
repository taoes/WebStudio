//! 限流与并发计数：令牌桶限速、并发名额、单 IP 计数，以及全局设置的共享快照。
//!
//! 本模块只依赖 [`Settings`] 这一纯数据类型，不依赖 tcp / udp / manager，可以单独测试。

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use super::model::Settings;

/// 一个限速单位包含的字节数：KB 按 1024 计算。
const BYTES_PER_KB: f64 = 1024.0;

/// 令牌桶限速器，按字节计量。
///
/// 桶容量为一秒的额度，并且至少能容纳一次请求的全部字节，因此单次大块读取不会永远等不到额度。
/// 长期平均速率不超过设定值；短时突发最多消耗一秒的额度。
pub struct RateLimiter {
    /// 每秒补充的字节数，始终大于 0。
    bytes_per_sec: f64,
    /// 桶状态，使用 std 互斥锁即可：临界区内没有 await，不会跨越异步点持锁。
    bucket: Mutex<Bucket>,
}

/// 令牌桶的内部状态。
struct Bucket {
    /// 当前可用的字节额度。
    tokens: f64,
    /// 上一次补充额度的时间。
    last: Instant,
}

impl RateLimiter {
    /// 按 KB/s 构造限速器；传入 0 表示不限速，返回 None，调用方据此跳过限速逻辑。
    pub fn from_kbps(kbps: u32) -> Option<Self> {
        if kbps == 0 {
            return None;
        }
        Some(Self {
            bytes_per_sec: f64::from(kbps) * BYTES_PER_KB,
            bucket: Mutex::new(Bucket {
                tokens: 0.0,
                last: Instant::now(),
            }),
        })
    }

    /// 异步等待，直到可以放行 `bytes` 个字节。
    ///
    /// 额度不足时按缺口计算需要等待的时长后睡眠，醒来后重新计算，因此并发调用者之间会互相排队。
    pub async fn acquire(&self, bytes: usize) {
        let need = bytes as f64;
        loop {
            let wait = {
                // 锁中毒只代表其他线程曾在持锁时 panic，桶状态仍可用，直接取回内部值。
                let mut bucket = self.bucket.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                let now = Instant::now();
                let elapsed = now.duration_since(bucket.last).as_secs_f64();
                let capacity = self.bytes_per_sec.max(need);
                bucket.tokens = (bucket.tokens + elapsed * self.bytes_per_sec).min(capacity);
                bucket.last = now;
                if bucket.tokens >= need {
                    bucket.tokens -= need;
                    None
                } else {
                    Some(Duration::from_secs_f64((need - bucket.tokens) / self.bytes_per_sec))
                }
            };
            match wait {
                None => return,
                Some(duration) => tokio::time::sleep(duration).await,
            }
        }
    }
}

/// 并发名额：持有期间占用一个名额，drop 时归还。
pub struct Slot {
    /// 被占用的计数器，归还时递减。
    counter: Arc<AtomicUsize>,
}

impl Drop for Slot {
    /// 归还名额。
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::SeqCst);
    }
}

/// 尝试占用一个名额。计数已达 `max` 时返回 None，且不修改计数器。
///
/// 使用 `fetch_update` 做比较并递增，保证多个连接同时到达时不会超过上限。
pub fn try_claim(counter: &Arc<AtomicUsize>, max: usize) -> Option<Slot> {
    counter
        .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |current| (current < max).then_some(current + 1))
        .ok()?;
    Some(Slot {
        counter: Arc::clone(counter),
    })
}

/// 单 IP 的并发 TCP 连接计数。以源 IP 为键，计数归零时删除该键，避免表无限增长。
#[derive(Default)]
pub struct PerIpLimiter {
    /// 源 IP 到当前连接数的映射。
    active: Mutex<HashMap<IpAddr, usize>>,
}

impl PerIpLimiter {
    /// 尝试为某个源 IP 占用一个连接名额。该 IP 的连接数已达 `max` 时返回 None。
    pub fn claim(this: &Arc<Self>, ip: IpAddr, max: usize) -> Option<IpSlot> {
        let mut active = this.active.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let count = active.entry(ip).or_insert(0);
        if *count >= max {
            return None;
        }
        *count += 1;
        Some(IpSlot {
            limiter: Arc::clone(this),
            ip,
        })
    }
}

/// 单 IP 连接名额，drop 时归还并在计数归零后清理表项。
pub struct IpSlot {
    /// 所属的计数表。
    limiter: Arc<PerIpLimiter>,
    /// 占用名额的源 IP。
    ip: IpAddr,
}

impl Drop for IpSlot {
    /// 递减该 IP 的计数，归零时移除表项。
    fn drop(&mut self) {
        let mut active = self
            .limiter
            .active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(count) = active.get_mut(&self.ip) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                active.remove(&self.ip);
            }
        }
    }
}

/// 全局共享的限制状态：全局 TCP / UDP 计数、单 IP 计数表，以及全局设置的当前值。
///
/// 所有规则共用同一个实例。设置通过读写锁保存，连接建立时读取快照，修改后立即对新连接生效。
pub struct GlobalLimits {
    /// 当前全局活跃 TCP 连接数。
    pub tcp_active: Arc<AtomicUsize>,
    /// 当前全局活跃 UDP 会话数。
    pub udp_active: Arc<AtomicUsize>,
    /// 单 IP 并发连接计数表。
    pub per_ip: Arc<PerIpLimiter>,
    /// 全局设置的当前值。
    settings: RwLock<Settings>,
}

impl GlobalLimits {
    /// 以给定设置创建全局限制状态，计数均从 0 开始。
    pub fn new(settings: Settings) -> Self {
        Self {
            tcp_active: Arc::new(AtomicUsize::new(0)),
            udp_active: Arc::new(AtomicUsize::new(0)),
            per_ip: Arc::new(PerIpLimiter::default()),
            settings: RwLock::new(settings),
        }
    }

    /// 返回当前设置的快照。读锁中毒时仍返回内部值。
    pub fn settings(&self) -> Settings {
        self.settings
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// 替换全局设置。新值对之后建立的连接生效，已存在的连接不受影响。
    pub fn set_settings(&self, settings: Settings) {
        *self.settings.write().unwrap_or_else(|poisoned| poisoned.into_inner()) = settings;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 计数名额达到上限后拒绝_释放后可再次占用() {
        let counter = Arc::new(AtomicUsize::new(0));
        let first = try_claim(&counter, 2).expect("第一个名额");
        let _second = try_claim(&counter, 2).expect("第二个名额");
        assert!(try_claim(&counter, 2).is_none());
        drop(first);
        assert!(try_claim(&counter, 2).is_some());
    }

    #[test]
    fn 单ip计数按地址隔离_归零后清理() {
        let limiter = Arc::new(PerIpLimiter::default());
        let a: IpAddr = "10.0.0.1".parse().unwrap();
        let b: IpAddr = "10.0.0.2".parse().unwrap();
        let slot_a = PerIpLimiter::claim(&limiter, a, 1).expect("a 的第一个连接");
        assert!(PerIpLimiter::claim(&limiter, a, 1).is_none());
        assert!(PerIpLimiter::claim(&limiter, b, 1).is_some());
        drop(slot_a);
        assert!(PerIpLimiter::claim(&limiter, a, 1).is_some());
        assert!(limiter.active.lock().unwrap().get(&b).is_none());
    }

    #[test]
    fn 限速为零时不创建限速器() {
        assert!(RateLimiter::from_kbps(0).is_none());
        assert!(RateLimiter::from_kbps(1).is_some());
    }

    #[tokio::test]
    async fn 令牌桶限制平均速率() {
        // 1 KB/s：桶初始为空，放行 2 KB 需要约 2 秒，这里只断言不低于 1.5 秒以容忍调度抖动。
        let limiter = RateLimiter::from_kbps(1).unwrap();
        let started = Instant::now();
        limiter.acquire(1024).await;
        limiter.acquire(1024).await;
        assert!(started.elapsed() >= Duration::from_millis(1500));
    }

    #[test]
    fn 全局设置可替换并读取快照() {
        let limits = GlobalLimits::new(Settings::default());
        assert!(limits.settings().enabled);
        limits.set_settings(Settings {
            enabled: false,
            ..Settings::default()
        });
        assert!(!limits.settings().enabled);
    }
}

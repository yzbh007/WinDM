use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Thread-safe token bucket rate limiter shared across active download workers.
/// Returns the duration a caller should sleep before consuming `bytes`, or `Duration::ZERO` if unlimited.
pub struct RateLimiter {
    unlimited: AtomicBool,
    inner: Mutex<RateLimiterInner>,
}

struct RateLimiterInner {
    bytes_per_sec: u64, // 0 = unlimited
    tokens: f64,
    last_refill: Instant,
}

impl Default for RateLimiter {
    fn default() -> Self {
        Self::new(0)
    }
}

impl RateLimiter {
    pub fn new(bytes_per_sec: u64) -> Self {
        Self {
            unlimited: AtomicBool::new(bytes_per_sec == 0),
            inner: Mutex::new(RateLimiterInner {
                bytes_per_sec,
                tokens: bytes_per_sec as f64,
                last_refill: Instant::now(),
            }),
        }
    }

    pub fn set_limit_bytes_per_sec(&self, bytes_per_sec: u64) {
        self.unlimited.store(bytes_per_sec == 0, Ordering::Release);
        if let Ok(mut guard) = self.inner.lock() {
            guard.bytes_per_sec = bytes_per_sec;
            guard.tokens = (bytes_per_sec as f64).min(guard.tokens.max(bytes_per_sec as f64 * 0.25));
            guard.last_refill = Instant::now();
        }
    }

    /// Reserve `bytes` from the bucket. If insufficient tokens, returns how long to wait.
    pub fn reserve(&self, bytes: usize) -> Duration {
        if self.unlimited.load(Ordering::Relaxed) {
            return Duration::ZERO;
        }
        let Ok(mut guard) = self.inner.lock() else {
            return Duration::ZERO;
        };
        if guard.bytes_per_sec == 0 {
            return Duration::ZERO;
        }

        let now = Instant::now();
        let elapsed = now.saturating_duration_since(guard.last_refill).as_secs_f64();
        let rate = guard.bytes_per_sec as f64;
        guard.tokens = (guard.tokens + elapsed * rate).min(rate);
        guard.last_refill = now;

        guard.tokens -= bytes as f64;
        if guard.tokens >= 0.0 {
            Duration::ZERO
        } else {
            let deficit = -guard.tokens;
            Duration::from_secs_f64((deficit / rate).min(1.0))
        }
    }
}

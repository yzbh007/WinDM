use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct ToastItem {
    pub message: String,
    pub created_at: Instant,
    pub lifetime: Duration,
}

impl ToastItem {
    pub fn opacity(&self, now: Instant) -> f32 {
        let elapsed = now.saturating_duration_since(self.created_at);
        if elapsed >= self.lifetime {
            return 0.0;
        }
        let fade_window = Duration::from_millis(260);
        let remain = self.lifetime.saturating_sub(elapsed);
        if remain < fade_window {
            (remain.as_secs_f32() / fade_window.as_secs_f32()).clamp(0.0, 1.0)
        } else {
            1.0
        }
    }
}

#[derive(Debug, Default)]
pub struct ToastQueue {
    items: Vec<ToastItem>,
}

impl ToastQueue {
    pub fn push(&mut self, message: impl Into<String>) {
        self.items.push(ToastItem {
            message: message.into(),
            created_at: Instant::now(),
            lifetime: Duration::from_millis(2400),
        });
        if self.items.len() > 5 {
            let overflow = self.items.len() - 5;
            self.items.drain(0..overflow);
        }
    }

    pub fn retain_alive(&mut self, now: Instant) {
        self.items
            .retain(|item| now.saturating_duration_since(item.created_at) < item.lifetime);
    }

    pub fn items(&self) -> &[ToastItem] {
        &self.items
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

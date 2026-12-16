use std::time::{Duration, Instant};

#[cfg(windows)]
mod imp {
    use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, GetClipboardSequenceNumber, IsClipboardFormatAvailable,
        OpenClipboard,
    };
    use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};

    const CF_UNICODETEXT: u32 = 13;

    pub fn sequence_number() -> u32 {
        unsafe { GetClipboardSequenceNumber() }
    }

    pub fn read_text() -> Option<String> {
        unsafe {
            if IsClipboardFormatAvailable(CF_UNICODETEXT).is_err() {
                return None;
            }
            if OpenClipboard(Some(HWND::default())).is_err() {
                return None;
            }
            let result = read_locked_unicode_text();
            let _ = CloseClipboard();
            result
        }
    }

    unsafe fn read_locked_unicode_text() -> Option<String> {
        let handle: HANDLE = unsafe { GetClipboardData(CF_UNICODETEXT) }.ok()?;
        let hglobal = HGLOBAL(handle.0);
        let ptr = unsafe { GlobalLock(hglobal) } as *const u16;
        if ptr.is_null() {
            return None;
        }
        let mut len = 0usize;
        unsafe {
            while *ptr.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            let text = String::from_utf16_lossy(slice);
            let _ = GlobalUnlock(hglobal);
            Some(text)
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn sequence_number() -> u32 {
        0
    }

    pub fn read_text() -> Option<String> {
        None
    }
}

/// Polls OS clipboard sequence number at a low frequency without triggering
/// false positives on startup for pre-existing clipboard contents.
pub struct ClipboardWatcher {
    last_seq: u32,
    last_checked: Instant,
    last_text: String,
    interval: Duration,
}

impl ClipboardWatcher {
    pub fn new(interval: Duration) -> Self {
        Self {
            last_seq: imp::sequence_number(),
            last_checked: Instant::now(),
            last_text: String::new(),
            interval,
        }
    }

    /// Sync current sequence number (e.g. when toggling monitoring on) so existing
    /// clipboard content doesn't trigger immediately.
    pub fn reset_baseline(&mut self) {
        self.last_seq = imp::sequence_number();
        self.last_checked = Instant::now();
    }

    /// Returns `Some(text)` only when the clipboard sequence number changed and
    /// readable Unicode text differs from the last emitted text.
    pub fn poll_changed_text(&mut self) -> Option<String> {
        let now = Instant::now();
        if now.saturating_duration_since(self.last_checked) < self.interval {
            return None;
        }
        self.last_checked = now;

        let seq = imp::sequence_number();
        if seq == self.last_seq {
            return None;
        }

        // Clipboard may be briefly locked by another app; only advance `last_seq` once read succeeds
        // or if format isn't text.
        let text = imp::read_text();
        self.last_seq = seq;

        let text = text?;
        if text.is_empty() || text == self.last_text {
            return None;
        }
        self.last_text = text.clone();
        Some(text)
    }
}

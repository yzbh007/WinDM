use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc;

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::mpsc;
    use std::thread::JoinHandle;

    use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::DataExchange::{
        AddClipboardFormatListener, CloseClipboard, GetClipboardData, GetClipboardSequenceNumber,
        IsClipboardFormatAvailable, OpenClipboard, RemoveClipboardFormatListener,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetMessageW,
        GetWindowLongPtrW, HWND_MESSAGE, MSG, PostMessageW, PostQuitMessage, RegisterClassW, SetWindowLongPtrW,
        TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLIPBOARDUPDATE, WM_CLOSE, WM_DESTROY, WNDCLASSW,
    };
    use windows::core::w;

    const CF_UNICODETEXT: u32 = 13;

    pub fn sequence_number() -> u32 {
        unsafe { GetClipboardSequenceNumber() }
    }

    fn read_text() -> Option<String> {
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
        const MAX_CLIPBOARD_U16: usize = 4096; // 8 KB cap for URL listener
        let handle: HANDLE = unsafe { GetClipboardData(CF_UNICODETEXT) }.ok()?;
        let hglobal = HGLOBAL(handle.0);
        let max_u16 = (unsafe { GlobalSize(hglobal) } / std::mem::size_of::<u16>()).min(MAX_CLIPBOARD_U16);
        if max_u16 == 0 {
            return None;
        }
        let ptr = unsafe { GlobalLock(hglobal) } as *const u16;
        if ptr.is_null() {
            return None;
        }
        let mut len = 0usize;
        unsafe {
            while len < max_u16 && *ptr.add(len) != 0 {
                len += 1;
            }
            // If no NUL terminator was found within MAX_CLIPBOARD_U16, ignore oversized/unterminated data
            // instead of returning a silently truncated URL.
            if len == max_u16 && max_u16 == MAX_CLIPBOARD_U16 {
                let _ = GlobalUnlock(hglobal);
                return None;
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            let text = String::from_utf16_lossy(slice);
            let _ = GlobalUnlock(hglobal);
            Some(text)
        }
    }

    struct ListenerState {
        enabled: Arc<AtomicBool>,
        last_seq: Arc<AtomicU32>,
        last_text: String,
        tx: mpsc::Sender<String>,
        on_change: Box<dyn Fn() + Send + 'static>,
    }

    unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_CLIPBOARDUPDATE => {
                let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut ListenerState;
                if !ptr.is_null() {
                    let state = unsafe { &mut *ptr };
                    if state.enabled.load(Ordering::Acquire) {
                        let seq = sequence_number();
                        let prev_seq = state.last_seq.load(Ordering::Acquire);
                        if seq != prev_seq {
                            let text = read_text();
                            state.last_seq.store(seq, Ordering::Release);
                            if let Some(text) = text
                                && !text.is_empty()
                                && text != state.last_text
                            {
                                state.last_text = text.clone();
                                if state.tx.send(text).is_ok() {
                                    (state.on_change)();
                                }
                            }
                        }
                    }
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                unsafe {
                    let _ = RemoveClipboardFormatListener(hwnd);
                    PostQuitMessage(0);
                }
                LRESULT(0)
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    pub struct PlatformListener {
        hwnd: isize,
        join: Option<JoinHandle<()>>,
    }

    impl PlatformListener {
        pub fn start(
            enabled: Arc<AtomicBool>,
            last_seq: Arc<AtomicU32>,
            tx: mpsc::Sender<String>,
            on_change: Box<dyn Fn() + Send + 'static>,
        ) -> Option<Self> {
            let (ready_tx, ready_rx) = mpsc::sync_channel::<isize>(1);

            let join = std::thread::Builder::new()
                .name("windm-clipboard-listener".to_string())
                .spawn(move || unsafe {
                    let Ok(hinstance) = GetModuleHandleW(None) else {
                        let _ = ready_tx.send(0);
                        return;
                    };
                    let class_name = w!("WinDMClipboardListener");
                    let wc = WNDCLASSW {
                        lpfnWndProc: Some(wnd_proc),
                        hInstance: hinstance.into(),
                        lpszClassName: class_name,
                        ..Default::default()
                    };
                    let _ = RegisterClassW(&wc);

                    let Ok(hwnd) = CreateWindowExW(
                        WINDOW_EX_STYLE::default(),
                        class_name,
                        w!("WinDMClipboardListener"),
                        WINDOW_STYLE::default(),
                        0,
                        0,
                        0,
                        0,
                        Some(HWND_MESSAGE),
                        None,
                        Some(hinstance.into()),
                        None,
                    ) else {
                        let _ = ready_tx.send(0);
                        return;
                    };

                    let mut state = Box::new(ListenerState {
                        enabled,
                        last_seq,
                        last_text: String::new(),
                        tx,
                        on_change,
                    });
                    SetWindowLongPtrW(
                        hwnd,
                        GWLP_USERDATA,
                        (&mut *state as *mut ListenerState) as *mut c_void as isize,
                    );

                    if AddClipboardFormatListener(hwnd).is_err() {
                        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                        let _ = DestroyWindow(hwnd);
                        let _ = ready_tx.send(0);
                        return;
                    }

                    let _ = ready_tx.send(hwnd.0 as isize);

                    let mut msg = MSG::default();
                    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }

                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    drop(state);
                })
                .ok()?;

            let hwnd = ready_rx.recv().ok()?;
            if hwnd == 0 {
                let _ = join.join();
                return None;
            }
            Some(Self { hwnd, join: Some(join) })
        }
    }

    impl Drop for PlatformListener {
        fn drop(&mut self) {
            if self.hwnd != 0 {
                unsafe {
                    let _ = PostMessageW(Some(HWND(self.hwnd as *mut c_void)), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
            if let Some(join) = self.join.take() {
                let _ = join.join();
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU32};
    use std::sync::mpsc;

    pub fn sequence_number() -> u32 {
        0
    }

    pub struct PlatformListener;

    impl PlatformListener {
        pub fn start(
            _enabled: Arc<AtomicBool>,
            _last_seq: Arc<AtomicU32>,
            _tx: mpsc::Sender<String>,
            _on_change: Box<dyn Fn() + Send + 'static>,
        ) -> Option<Self> {
            None
        }
    }
}

/// Event-driven OS clipboard watcher using Windows `AddClipboardFormatListener`.
/// Uses zero CPU/GPU polling when idle and wakes the UI thread only on real clipboard changes.
pub struct ClipboardWatcher {
    enabled: Arc<AtomicBool>,
    last_seq: Arc<AtomicU32>,
    rx: mpsc::Receiver<String>,
    _listener: Option<imp::PlatformListener>,
}

impl ClipboardWatcher {
    pub fn new(enabled: bool, on_change: impl Fn() + Send + 'static) -> Self {
        let enabled_flag = Arc::new(AtomicBool::new(enabled));
        let last_seq = Arc::new(AtomicU32::new(imp::sequence_number()));
        let (tx, rx) = mpsc::channel();
        let listener = imp::PlatformListener::start(
            Arc::clone(&enabled_flag),
            Arc::clone(&last_seq),
            tx,
            Box::new(on_change),
        );
        Self {
            enabled: enabled_flag,
            last_seq,
            rx,
            _listener: listener,
        }
    }

    /// Enable or disable monitoring. When enabling, resets the baseline sequence number
    /// so pre-existing clipboard contents don't trigger immediately.
    pub fn set_enabled(&mut self, enabled: bool) {
        if enabled {
            self.reset_baseline();
        }
        self.enabled.store(enabled, Ordering::Release);
    }

    /// Sync current sequence number so existing clipboard content doesn't trigger immediately.
    pub fn reset_baseline(&mut self) {
        self.last_seq.store(imp::sequence_number(), Ordering::Release);
        while self.rx.try_recv().is_ok() {}
    }

    /// Non-blocking drain of the latest changed Unicode text pushed by the OS listener.
    pub fn poll_changed_text(&mut self) -> Option<String> {
        let mut latest = None;
        while let Ok(text) = self.rx.try_recv() {
            latest = Some(text);
        }
        latest
    }
}

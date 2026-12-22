#[cfg(windows)]
mod imp {
    use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM};
    use windows::Win32::System::Threading::{
        CreateMutexW, GetCurrentProcessId, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, FindWindowW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SW_RESTORE,
        SW_SHOW, SetForegroundWindow, ShowWindow,
    };
    use windows::core::{BOOL, PCWSTR};

    pub struct SingleInstanceGuard(HANDLE);

    impl Drop for SingleInstanceGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }

    /// Acquire a session-local named mutex. Returns `None` if another instance already holds it.
    pub fn acquire_single_instance(name: &str) -> Option<SingleInstanceGuard> {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let handle = CreateMutexW(None, false, PCWSTR(wide.as_ptr())).ok()?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(handle);
                return None;
            }
            Some(SingleInstanceGuard(handle))
        }
    }

    /// Acquire a single-instance mutex, retrying up to `timeout_ms` while an older instance exits.
    pub fn acquire_single_instance_with_wait(name: &str, timeout_ms: u64) -> Option<SingleInstanceGuard> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(timeout_ms);
        loop {
            if let Some(guard) = acquire_single_instance(name) {
                return Some(guard);
            }
            if std::time::Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }

    /// Wait for the specified process ID to terminate (used during auto-update restart handoff).
    pub fn wait_for_process_exit(pid: u32, timeout_ms: u32) {
        if pid == 0 {
            return;
        }
        unsafe {
            if let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                let _ = WaitForSingleObject(handle, timeout_ms);
                let _ = CloseHandle(handle);
            }
        }
    }

    struct SearchCtx {
        current_pid: u32,
        title_prefix: String,
        found: HWND,
    }

    unsafe extern "system" fn enum_windows_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        unsafe {
            let ctx = &mut *(lparam.0 as *mut SearchCtx);
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == 0 || pid == ctx.current_pid || !IsWindowVisible(hwnd).as_bool() {
                return BOOL(1);
            }
            let mut buf = [0u16; 256];
            let len = GetWindowTextW(hwnd, &mut buf);
            if len > 0 {
                let title = String::from_utf16_lossy(&buf[..len as usize]);
                if title.starts_with(&ctx.title_prefix) {
                    ctx.found = hwnd;
                    return BOOL(0);
                }
            }
            BOOL(1)
        }
    }

    /// Find an existing WinDM window using `FindWindowW` (falling back to a visible top-level
    /// window whose title starts with `title_prefix`) and bring it to the foreground.
    pub fn activate_existing_window(exact_title: &str, title_prefix: &str) -> bool {
        let wide: Vec<u16> = exact_title.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let mut hwnd = FindWindowW(None, PCWSTR(wide.as_ptr())).unwrap_or(HWND::default());
            if hwnd.is_invalid() || hwnd.0.is_null() {
                let mut ctx = SearchCtx {
                    current_pid: GetCurrentProcessId(),
                    title_prefix: title_prefix.to_string(),
                    found: HWND::default(),
                };
                let _ = EnumWindows(Some(enum_windows_proc), LPARAM(&mut ctx as *mut _ as isize));
                hwnd = ctx.found;
            }
            if hwnd.is_invalid() || hwnd.0.is_null() {
                return false;
            }
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            } else {
                let _ = ShowWindow(hwnd, SW_SHOW);
            }
            let _ = SetForegroundWindow(hwnd);
            true
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub struct SingleInstanceGuard;

    pub fn acquire_single_instance(_name: &str) -> Option<SingleInstanceGuard> {
        Some(SingleInstanceGuard)
    }

    pub fn acquire_single_instance_with_wait(_name: &str, _timeout_ms: u64) -> Option<SingleInstanceGuard> {
        Some(SingleInstanceGuard)
    }

    pub fn wait_for_process_exit(_pid: u32, _timeout_ms: u32) {}

    pub fn activate_existing_window(_exact_title: &str, _title_prefix: &str) -> bool {
        false
    }
}

pub use imp::{
    SingleInstanceGuard, acquire_single_instance, acquire_single_instance_with_wait, activate_existing_window,
    wait_for_process_exit,
};

use std::path::Path;
use windm_core::format_size_bytes;

#[derive(Debug, Clone)]
pub struct DiskSpaceInfo {
    pub drive_label: String,
    pub free_bytes: u64,
    pub formatted_free: String,
}

impl DiskSpaceInfo {
    pub fn unknown(drive_label: String) -> Self {
        Self {
            drive_label,
            free_bytes: 0,
            formatted_free: "-- GB".to_string(),
        }
    }
}

pub fn extract_drive_letter(path: &str) -> String {
    let trimmed = path.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return (bytes[0] as char).to_ascii_uppercase().to_string();
    }
    "C".to_string()
}

/// Resolve the current user's Downloads folder via Win32 `SHGetKnownFolderPath(FOLDERID_Downloads)`,
/// falling back to `%USERPROFILE%\Downloads`.
pub fn default_download_dir() -> String {
    #[cfg(windows)]
    {
        use windows::Win32::System::Com::CoTaskMemFree;
        use windows::Win32::UI::Shell::{FOLDERID_Downloads, KF_FLAG_DEFAULT, SHGetKnownFolderPath};

        unsafe {
            if let Ok(pwstr) = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None) {
                let s = pwstr.to_string().ok();
                CoTaskMemFree(Some(pwstr.0 as *const _));
                if let Some(dir) = s
                    && !dir.is_empty()
                {
                    return dir;
                }
            }
        }
    }

    if let Ok(profile) = std::env::var("USERPROFILE")
        && !profile.is_empty()
    {
        return format!("{}\\Downloads", profile.trim_end_matches(['\\', '/']));
    }
    "C:\\Downloads".to_string()
}

/// Query free disk space for the volume hosting `path` via Win32 `GetDiskFreeSpaceExW`.
pub fn disk_free_space_for_path(path: &str) -> DiskSpaceInfo {
    let drive = extract_drive_letter(path);

    #[cfg(windows)]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
        use windows::core::PCWSTR;

        let target = if Path::new(path).exists() {
            path.to_string()
        } else {
            format!("{drive}:\\")
        };

        let wide: Vec<u16> = OsStr::new(&target).encode_wide().chain(std::iter::once(0)).collect();
        let mut free_bytes_available: u64 = 0;
        let mut total_bytes: u64 = 0;
        let mut total_free_bytes: u64 = 0;

        let ok = unsafe {
            GetDiskFreeSpaceExW(
                PCWSTR(wide.as_ptr()),
                Some(&mut free_bytes_available),
                Some(&mut total_bytes),
                Some(&mut total_free_bytes),
            )
        };

        if ok.is_ok() {
            return DiskSpaceInfo {
                drive_label: drive,
                free_bytes: free_bytes_available,
                formatted_free: format_size_bytes(free_bytes_available),
            };
        }
    }

    DiskSpaceInfo::unknown(drive)
}

/// Format a Unix timestamp (seconds since 1970-01-01 UTC) in the local system timezone
/// as `YYYY-MM-DD HH:MM:SS`.
pub fn format_local_timestamp(unix_secs: i64) -> String {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
        use windows::Win32::Storage::FileSystem::FileTimeToLocalFileTime;
        use windows::Win32::System::Time::FileTimeToSystemTime;

        // Windows FILETIME counts 100-ns intervals since 1601-01-01 UTC.
        const UNIX_TO_FILETIME_SECS: i64 = 11_644_473_600;
        let ticks = (unix_secs.saturating_add(UNIX_TO_FILETIME_SECS)).saturating_mul(10_000_000);
        if ticks >= 0 {
            let utc_ft = FILETIME {
                dwLowDateTime: (ticks as u64 & 0xFFFF_FFFF) as u32,
                dwHighDateTime: ((ticks as u64 >> 32) & 0xFFFF_FFFF) as u32,
            };
            let mut local_ft = FILETIME::default();
            let mut st = SYSTEMTIME::default();
            unsafe {
                if FileTimeToLocalFileTime(&utc_ft, &mut local_ft).is_ok()
                    && FileTimeToSystemTime(&local_ft, &mut st).is_ok()
                {
                    return format!(
                        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
                        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond
                    );
                }
            }
        }
    }
    let _ = unix_secs;
    String::new()
}

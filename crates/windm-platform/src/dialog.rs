use std::path::Path;

/// Open native Win32 `IFileOpenDialog` in folder-picker mode.
pub fn pick_folder(initial_dir: Option<&str>) -> Option<String> {
    #[cfg(windows)]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
            CoUninitialize,
        };
        use windows::Win32::UI::Shell::{
            FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IShellItem,
            SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
        };
        use windows::core::PCWSTR;

        unsafe {
            let coinit = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let should_uninit = coinit.is_ok();

            let result = (|| -> Option<String> {
                let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
                let opts = dialog.GetOptions().ok()?;
                dialog.SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;

                if let Some(dir) = initial_dir
                    && Path::new(dir).is_dir()
                {
                    let wide: Vec<u16> = OsStr::new(dir).encode_wide().chain(std::iter::once(0)).collect();
                    if let Ok(folder_item) =
                        SHCreateItemFromParsingName::<PCWSTR, _, IShellItem>(PCWSTR(wide.as_ptr()), None)
                    {
                        let _ = dialog.SetFolder(&folder_item);
                    }
                }

                if dialog.Show(None).is_err() {
                    return None;
                }

                let item = dialog.GetResult().ok()?;
                let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
                let path_str = pwstr.to_string().ok();
                CoTaskMemFree(Some(pwstr.0 as *const _));
                path_str
            })();

            if should_uninit {
                CoUninitialize();
            }
            result
        }
    }

    #[cfg(not(windows))]
    {
        let _ = initial_dir;
        None
    }
}

/// Open native Win32 `IFileOpenDialog` filtered to `.torrent` files.
pub fn pick_torrent_file(initial_dir: Option<&str>) -> Option<String> {
    #[cfg(windows)]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
            CoUninitialize,
        };
        use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
        use windows::Win32::UI::Shell::{
            FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FileOpenDialog, IFileOpenDialog, IShellItem,
            SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
        };
        use windows::core::PCWSTR;

        unsafe {
            let coinit = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let should_uninit = coinit.is_ok();

            let result = (|| -> Option<String> {
                let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
                let opts = dialog.GetOptions().ok()?;
                dialog.SetOptions(opts | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST).ok()?;

                let name_torrent: Vec<u16> = OsStr::new("BitTorrent (*.torrent)")
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();
                let spec_torrent: Vec<u16> = OsStr::new("*.torrent")
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();
                let name_all: Vec<u16> = OsStr::new("All Files (*.*)")
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();
                let spec_all: Vec<u16> = OsStr::new("*.*").encode_wide().chain(std::iter::once(0)).collect();
                let filters = [
                    COMDLG_FILTERSPEC {
                        pszName: PCWSTR(name_torrent.as_ptr()),
                        pszSpec: PCWSTR(spec_torrent.as_ptr()),
                    },
                    COMDLG_FILTERSPEC {
                        pszName: PCWSTR(name_all.as_ptr()),
                        pszSpec: PCWSTR(spec_all.as_ptr()),
                    },
                ];
                let _ = dialog.SetFileTypes(&filters);
                let _ = dialog.SetFileTypeIndex(1);

                if let Some(dir) = initial_dir
                    && Path::new(dir).is_dir()
                {
                    let wide: Vec<u16> = OsStr::new(dir).encode_wide().chain(std::iter::once(0)).collect();
                    if let Ok(folder_item) =
                        SHCreateItemFromParsingName::<PCWSTR, _, IShellItem>(PCWSTR(wide.as_ptr()), None)
                    {
                        let _ = dialog.SetFolder(&folder_item);
                    }
                }

                if dialog.Show(None).is_err() {
                    return None;
                }

                let item = dialog.GetResult().ok()?;
                let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
                let path_str = pwstr.to_string().ok();
                CoTaskMemFree(Some(pwstr.0 as *const _));
                path_str
            })();

            if should_uninit {
                CoUninitialize();
            }
            result
        }
    }

    #[cfg(not(windows))]
    {
        let _ = initial_dir;
        None
    }
}

/// Open native Win32 `IFileSaveDialog` pre-filled with `initial_path`'s folder and filename.
pub fn save_file_as(initial_path: &str) -> Option<String> {
    #[cfg(windows)]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
            CoUninitialize,
        };
        use windows::Win32::UI::Shell::{
            FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FileSaveDialog, IFileSaveDialog, IShellItem,
            SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
        };
        use windows::core::PCWSTR;

        unsafe {
            let coinit = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let should_uninit = coinit.is_ok();

            let result = (|| -> Option<String> {
                let dialog: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
                let opts = dialog.GetOptions().ok()?;
                dialog
                    .SetOptions(opts | FOS_OVERWRITEPROMPT | FOS_FORCEFILESYSTEM)
                    .ok()?;

                let p = Path::new(initial_path);
                if let Some(parent) = p.parent()
                    && parent.is_dir()
                {
                    let wide: Vec<u16> = OsStr::new(parent).encode_wide().chain(std::iter::once(0)).collect();
                    if let Ok(folder_item) =
                        SHCreateItemFromParsingName::<PCWSTR, _, IShellItem>(PCWSTR(wide.as_ptr()), None)
                    {
                        let _ = dialog.SetFolder(&folder_item);
                    }
                }
                if let Some(fname) = p.file_name() {
                    let wide: Vec<u16> = OsStr::new(fname).encode_wide().chain(std::iter::once(0)).collect();
                    let _ = dialog.SetFileName(PCWSTR(wide.as_ptr()));
                }

                if dialog.Show(None).is_err() {
                    return None;
                }

                let item = dialog.GetResult().ok()?;
                let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
                let path_str = pwstr.to_string().ok();
                CoTaskMemFree(Some(pwstr.0 as *const _));
                path_str
            })();

            if should_uninit {
                CoUninitialize();
            }
            result
        }
    }

    #[cfg(not(windows))]
    {
        let _ = initial_path;
        None
    }
}

/// Sync Windows 11 native title bar dark mode and caption background color via DWM.
pub fn set_window_titlebar_appearance(hwnd_raw: isize, is_dark: bool, caption_rgb: Option<[u8; 3]>) {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::{COLORREF, HWND};
        use windows::Win32::Graphics::Dwm::{
            DWMWA_CAPTION_COLOR, DWMWA_COLOR_DEFAULT, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute,
        };

        let hwnd = HWND(hwnd_raw as *mut _);
        let dark_val: i32 = i32::from(is_dark);
        let color_val: u32 = match caption_rgb {
            Some([r, g, b]) => u32::from(r) | (u32::from(g) << 8) | (u32::from(b) << 16),
            None => DWMWA_COLOR_DEFAULT,
        };
        let color_ref = COLORREF(color_val);
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&raw const dark_val).cast(),
                std::mem::size_of::<i32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_CAPTION_COLOR,
                (&raw const color_ref).cast(),
                std::mem::size_of::<COLORREF>() as u32,
            );
        }
    }

    #[cfg(not(windows))]
    {
        let _ = (hwnd_raw, is_dark, caption_rgb);
    }
}

/// Query the primary monitor's usable work area (excluding taskbar) in 96-DPI logical pixels.
pub fn primary_work_area_logical() -> Option<[f32; 2]> {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::RECT;
        use windows::Win32::Graphics::Gdi::{GetDC, GetDeviceCaps, LOGPIXELSX, LOGPIXELSY, ReleaseDC};
        use windows::Win32::UI::WindowsAndMessaging::{
            SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
        };

        let mut rect = RECT::default();
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                Some((&raw mut rect).cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
            .is_ok()
        };
        if !ok {
            return None;
        }
        let width_px = (rect.right - rect.left) as f32;
        let height_px = (rect.bottom - rect.top) as f32;
        if width_px <= 0.0 || height_px <= 0.0 {
            return None;
        }

        let (dpi_x, dpi_y) = unsafe {
            let hdc = GetDC(None);
            if hdc.is_invalid() {
                (96.0, 96.0)
            } else {
                let x = GetDeviceCaps(Some(hdc), LOGPIXELSX).max(96) as f32;
                let y = GetDeviceCaps(Some(hdc), LOGPIXELSY).max(96) as f32;
                let _ = ReleaseDC(None, hdc);
                (x, y)
            }
        };

        Some([(width_px * 96.0 / dpi_x).round(), (height_px * 96.0 / dpi_y).round()])
    }

    #[cfg(not(windows))]
    {
        None
    }
}

/// Open parent directory or highlight target file in Windows Explorer.
pub fn open_in_explorer(target_path: &str, file_missing: bool) -> String {
    let normalized = target_path.replace('/', "\\");
    let path = Path::new(&normalized);
    let parent_dir = path
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| normalized.clone());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::process::Command;

        let explorer_exe = std::env::var_os("WINDIR")
            .map(|w| std::path::PathBuf::from(w).join("explorer.exe"))
            .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows\explorer.exe"));

        if !file_missing && path.exists() {
            // Must use raw_arg so `/select,"path"` isn't wrapped as `"/select,path"` (which Explorer ignores!)
            let _ = Command::new(&explorer_exe)
                .raw_arg(format!("/select,\"{normalized}\""))
                .spawn();
        } else if Path::new(&parent_dir).exists() {
            let _ = Command::new(&explorer_exe).raw_arg(format!("\"{parent_dir}\"")).spawn();
        }
    }

    if file_missing || !path.exists() {
        parent_dir
    } else {
        normalized
    }
}

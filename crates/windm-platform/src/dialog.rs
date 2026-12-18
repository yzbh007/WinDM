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
                let dialog: IFileOpenDialog =
                    CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
                let opts = dialog.GetOptions().ok()?;
                dialog
                    .SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)
                    .ok()?;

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
                let dialog: IFileSaveDialog =
                    CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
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

        if !file_missing && path.exists() {
            // Must use raw_arg so `/select,"path"` isn't wrapped as `"/select,path"` (which Explorer ignores!)
            let _ = Command::new("explorer.exe")
                .raw_arg(format!("/select,\"{normalized}\""))
                .spawn();
        } else if Path::new(&parent_dir).exists() {
            let _ = Command::new("explorer.exe")
                .raw_arg(format!("\"{parent_dir}\""))
                .spawn();
        }
    }

    if file_missing || !path.exists() {
        parent_dir
    } else {
        normalized
    }
}

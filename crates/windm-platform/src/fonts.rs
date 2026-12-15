use std::path::PathBuf;
use windm_core::Language;

#[derive(Debug, Clone)]
pub struct LoadedFonts {
    pub proportional_name: Option<String>,
    pub proportional_bytes: Option<Vec<u8>>,
    pub monospace_name: Option<String>,
    pub monospace_bytes: Option<Vec<u8>>,
}

/// Dynamically discover Windows font directories via environment variables and Known Folder API
/// (no hardcoded `C:\Windows\Fonts`).
fn discover_font_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();

    #[cfg(windows)]
    {
        use windows::Win32::System::Com::CoTaskMemFree;
        use windows::Win32::UI::Shell::{FOLDERID_Fonts, KF_FLAG_DEFAULT, SHGetKnownFolderPath};

        unsafe {
            if let Ok(pwstr) = SHGetKnownFolderPath(&FOLDERID_Fonts, KF_FLAG_DEFAULT, None) {
                if let Ok(path_str) = pwstr.to_string()
                    && !path_str.is_empty()
                {
                    push_unique_dir(&mut dirs, PathBuf::from(path_str));
                }
                CoTaskMemFree(Some(pwstr.0 as *const _));
            }
        }
    }

    // System environment variables (%WINDIR%, %SystemRoot%)
    for env_key in ["WINDIR", "SystemRoot"] {
        if let Ok(root) = std::env::var(env_key)
            && !root.is_empty()
        {
            push_unique_dir(&mut dirs, PathBuf::from(root).join("Fonts"));
        }
    }

    // Per-user installed fonts (%LOCALAPPDATA%\Microsoft\Windows\Fonts)
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA")
        && !local_app_data.is_empty()
    {
        push_unique_dir(
            &mut dirs,
            PathBuf::from(local_app_data)
                .join("Microsoft")
                .join("Windows")
                .join("Fonts"),
        );
    }

    dirs
}

fn push_unique_dir(dirs: &mut Vec<PathBuf>, candidate: PathBuf) {
    if candidate.is_dir() && !dirs.iter().any(|d| d.eq_ignore_ascii_case(&candidate)) {
        dirs.push(candidate);
    }
}

trait PathAsciiEq {
    fn eq_ignore_ascii_case(&self, other: &PathBuf) -> bool;
}

impl PathAsciiEq for PathBuf {
    fn eq_ignore_ascii_case(&self, other: &PathBuf) -> bool {
        self.to_string_lossy()
            .eq_ignore_ascii_case(&other.to_string_lossy())
    }
}

fn find_first_font(dirs: &[PathBuf], candidates: &[&str]) -> Option<(String, Vec<u8>)> {
    for filename in candidates {
        for dir in dirs {
            let path = dir.join(filename);
            if path.is_file()
                && let Ok(bytes) = std::fs::read(&path)
                && !bytes.is_empty()
            {
                return Some(((*filename).to_string(), bytes));
            }
        }
    }
    None
}

/// Load only the active locale's proportional system font + monospace numeric font
/// so memory stays minimal (~20–50 MB target).
pub fn load_system_fonts_for_language(language: Language) -> LoadedFonts {
    let dirs = discover_font_dirs();

    let prop_candidates: &[&str] = match language {
        Language::ZhCn => &["msyh.ttc", "msyh.ttf", "simsun.ttc", "segoeui.ttf"],
        Language::ZhTw => &["msjh.ttc", "msjh.ttf", "mingliu.ttc", "msyh.ttc", "segoeui.ttf"],
        Language::Ja => &["YuGothM.ttc", "YuGothR.ttc", "meiryo.ttc", "msgothic.ttc", "segoeui.ttf"],
        Language::Ko => &["malgun.ttf", "gulim.ttc", "segoeui.ttf"],
        Language::En => &["segoeui.ttf", "arial.ttf", "msyh.ttc"],
    };

    let mono_candidates: &[&str] = &[
        "CascadiaMono.ttf",
        "CascadiaCode.ttf",
        "consola.ttf",
        "lucon.ttf",
    ];

    let proportional = find_first_font(&dirs, prop_candidates);
    let monospace = find_first_font(&dirs, mono_candidates);

    LoadedFonts {
        proportional_name: proportional.as_ref().map(|(n, _)| n.clone()),
        proportional_bytes: proportional.map(|(_, b)| b),
        monospace_name: monospace.as_ref().map(|(n, _)| n.clone()),
        monospace_bytes: monospace.map(|(_, b)| b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_system_fonts_dynamically() {
        let dirs = discover_font_dirs();
        assert!(!dirs.is_empty(), "should discover at least one font directory from OS/env");

        let loaded = load_system_fonts_for_language(Language::ZhCn);
        assert!(loaded.proportional_bytes.is_some(), "should load zh-CN proportional font");
        assert!(loaded.monospace_bytes.is_some(), "should load monospace font");
    }
}

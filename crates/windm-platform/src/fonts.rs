use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use windm_core::Language;

#[derive(Debug, Clone)]
pub struct FontEntry {
    pub name: String,
    pub bytes: Arc<Vec<u8>>,
    pub ttc_index: u32,
}

#[derive(Debug, Clone)]
pub struct LoadedFonts {
    /// Ordered proportional fonts: primary language font first, followed by
    /// cross-language CJK/Latin fallbacks so mixed-script UI (e.g. language
    /// dropdown, filenames, paths) never renders tofu boxes.
    pub proportional_chain: Vec<FontEntry>,
    pub monospace: Option<FontEntry>,
}

static FONT_CACHE: OnceLock<Mutex<HashMap<String, Arc<Vec<u8>>>>> = OnceLock::new();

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
    fn eq_ignore_ascii_case(&self, other: &Path) -> bool;
}

impl PathAsciiEq for PathBuf {
    fn eq_ignore_ascii_case(&self, other: &Path) -> bool {
        self.to_string_lossy().eq_ignore_ascii_case(&other.to_string_lossy())
    }
}

/// Inspect TrueType Collection (`ttcf`) header to safely pick a requested subfont index
/// (e.g. index 1 for `Yu Gothic UI` / `Microsoft YaHei UI` / `Microsoft JhengHei UI`
/// which have balanced UI vertical metrics instead of tall document line-heights).
fn clamp_ttc_index(bytes: &[u8], preferred_index: u32) -> u32 {
    if preferred_index == 0 || bytes.len() < 12 || &bytes[0..4] != b"ttcf" {
        return 0;
    }
    let num_fonts = u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    if preferred_index < num_fonts {
        preferred_index
    } else {
        0
    }
}

fn load_cached_font(dirs: &[PathBuf], filename: &str, preferred_ttc_index: u32) -> Option<FontEntry> {
    let cache = FONT_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = filename.to_ascii_lowercase();

    if let Ok(guard) = cache.lock()
        && let Some(bytes) = guard.get(&key)
    {
        let ttc_index = clamp_ttc_index(bytes, preferred_ttc_index);
        return Some(FontEntry {
            name: format!("{filename}#{ttc_index}"),
            bytes: Arc::clone(bytes),
            ttc_index,
        });
    }

    for dir in dirs {
        let path = dir.join(filename);
        if path.is_file()
            && let Ok(raw) = std::fs::read(&path)
            && !raw.is_empty()
        {
            let arc = Arc::new(raw);
            let ttc_index = clamp_ttc_index(&arc, preferred_ttc_index);
            if let Ok(mut guard) = cache.lock() {
                guard.insert(key, Arc::clone(&arc));
            }
            return Some(FontEntry {
                name: format!("{filename}#{ttc_index}"),
                bytes: arc,
                ttc_index,
            });
        }
    }

    None
}

fn find_first_font(dirs: &[PathBuf], candidates: &[(&str, u32)]) -> Option<FontEntry> {
    for &(filename, idx) in candidates {
        if let Some(entry) = load_cached_font(dirs, filename, idx) {
            return Some(entry);
        }
    }
    None
}

fn push_unique_font(chain: &mut Vec<FontEntry>, entry: Option<FontEntry>) {
    if let Some(e) = entry
        && !chain.iter().any(|existing| existing.name.eq_ignore_ascii_case(&e.name))
    {
        chain.push(e);
    }
}

/// Load the active locale's primary system font plus ordered cross-language fallbacks
/// (Latin, Simplified Chinese, Traditional Chinese, Japanese UI, Korean) and a
/// monospace font for metrics/paths.
pub fn load_system_fonts_for_language(language: Language) -> LoadedFonts {
    let dirs = discover_font_dirs();

    let zh_cn = || {
        find_first_font(
            &dirs,
            &[("msyh.ttc", 1), ("msyh.ttc", 0), ("msyh.ttf", 0), ("simsun.ttc", 0)],
        )
    };
    let zh_tw = || {
        find_first_font(
            &dirs,
            &[("msjh.ttc", 1), ("msjh.ttc", 0), ("msjh.ttf", 0), ("mingliu.ttc", 0)],
        )
    };
    let ja = || {
        find_first_font(
            &dirs,
            &[
                ("YuGothM.ttc", 1),
                ("YuGothR.ttc", 1),
                ("meiryo.ttc", 2),
                ("meiryo.ttc", 0),
                ("msgothic.ttc", 0),
            ],
        )
    };
    let ko = || find_first_font(&dirs, &[("malgun.ttf", 0), ("gulim.ttc", 0)]);
    let latin = || find_first_font(&dirs, &[("segoeui.ttf", 0), ("arial.ttf", 0)]);

    let mut proportional_chain = Vec::new();
    match language {
        Language::ZhCn => {
            push_unique_font(&mut proportional_chain, zh_cn());
            push_unique_font(&mut proportional_chain, latin());
            push_unique_font(&mut proportional_chain, zh_tw());
            push_unique_font(&mut proportional_chain, ja());
            push_unique_font(&mut proportional_chain, ko());
        }
        Language::ZhTw => {
            push_unique_font(&mut proportional_chain, zh_tw());
            push_unique_font(&mut proportional_chain, latin());
            push_unique_font(&mut proportional_chain, zh_cn());
            push_unique_font(&mut proportional_chain, ja());
            push_unique_font(&mut proportional_chain, ko());
        }
        Language::Ja => {
            push_unique_font(&mut proportional_chain, ja());
            push_unique_font(&mut proportional_chain, latin());
            push_unique_font(&mut proportional_chain, zh_cn());
            push_unique_font(&mut proportional_chain, zh_tw());
            push_unique_font(&mut proportional_chain, ko());
        }
        Language::Ko => {
            push_unique_font(&mut proportional_chain, ko());
            push_unique_font(&mut proportional_chain, latin());
            push_unique_font(&mut proportional_chain, zh_cn());
            push_unique_font(&mut proportional_chain, zh_tw());
            push_unique_font(&mut proportional_chain, ja());
        }
        Language::En => {
            push_unique_font(&mut proportional_chain, latin());
            push_unique_font(&mut proportional_chain, zh_cn());
            push_unique_font(&mut proportional_chain, zh_tw());
            push_unique_font(&mut proportional_chain, ja());
            push_unique_font(&mut proportional_chain, ko());
        }
    }

    // Prefer static Regular monospace fonts (Consolas) over variable fonts
    // (`CascadiaMono.ttf` / `CascadiaCode.ttf` on Windows 11 ship as variable
    // fonts with an `fvar` table; egui's `ab_glyph` rasterizer renders their
    // default base outline without variation interpolation, which appears overly
    // thin/washed-out).
    let monospace = find_first_font(
        &dirs,
        &[
            ("consola.ttf", 0),
            ("CascadiaMono.ttf", 0),
            ("CascadiaCode.ttf", 0),
            ("lucon.ttf", 0),
        ],
    );

    LoadedFonts {
        proportional_chain,
        monospace,
    }
}

/// Read Windows Accessibility "Text size" (`HKCU\Software\Microsoft\Accessibility\TextScaleFactor`),
/// which browsers (Chrome/Edge) apply to CSS `rem` typography & layout while `winit`/`eframe` ignores it.
/// Returns a clamped scale factor in `1.0..=2.0` (e.g. `140` -> `1.4`).
pub fn system_text_scale_factor() -> f32 {
    #[cfg(windows)]
    {
        use windows::Win32::System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_READ, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
        };
        use windows::core::w;

        unsafe {
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                w!("Software\\Microsoft\\Accessibility"),
                Some(0),
                KEY_READ,
                &mut hkey,
            )
            .is_ok()
            {
                let mut val: u32 = 100;
                let mut val_size = std::mem::size_of::<u32>() as u32;
                let mut reg_type = REG_VALUE_TYPE::default();
                let res = RegQueryValueExW(
                    hkey,
                    w!("TextScaleFactor"),
                    None,
                    Some(&mut reg_type),
                    Some((&mut val as *mut u32).cast::<u8>()),
                    Some(&mut val_size),
                );
                let _ = RegCloseKey(hkey);
                if res.is_ok() && (100..=225).contains(&val) {
                    return (val as f32 / 100.0).clamp(1.0, 2.0);
                }
            }
        }
    }
    1.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_system_fonts_dynamically() {
        let dirs = discover_font_dirs();
        assert!(
            !dirs.is_empty(),
            "should discover at least one font directory from OS/env"
        );

        let loaded = load_system_fonts_for_language(Language::ZhCn);
        assert!(
            !loaded.proportional_chain.is_empty(),
            "should load zh-CN proportional font chain"
        );
        assert!(loaded.monospace.is_some(), "should load monospace font");

        let ja_loaded = load_system_fonts_for_language(Language::Ja);
        assert!(
            !ja_loaded.proportional_chain.is_empty(),
            "should load ja proportional font chain"
        );
    }
}

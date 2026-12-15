use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeMode {
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Language {
    ZhCn,
    ZhTw,
    En,
    Ja,
    Ko,
}

impl Language {
    pub const ALL: [Self; 5] = [Self::ZhCn, Self::ZhTw, Self::En, Self::Ja, Self::Ko];

    pub fn locale_code(self) -> &'static str {
        match self {
            Self::ZhCn => "zh-CN",
            Self::ZhTw => "zh-TW",
            Self::En => "en",
            Self::Ja => "ja",
            Self::Ko => "ko",
        }
    }

    pub fn native_name(self) -> &'static str {
        match self {
            Self::ZhCn => "简体中文",
            Self::ZhTw => "繁體中文",
            Self::En => "English",
            Self::Ja => "日本語",
            Self::Ko => "한국어",
        }
    }

    pub fn from_system_locale(raw: &str) -> Self {
        let lower = raw.trim().to_ascii_lowercase();
        if lower.starts_with("zh") {
            if lower.contains("tw") || lower.contains("hk") || lower.contains("mo") || lower.contains("hant") {
                Self::ZhTw
            } else {
                Self::ZhCn
            }
        } else if lower.starts_with("ja") {
            Self::Ja
        } else if lower.starts_with("ko") {
            Self::Ko
        } else if lower.starts_with("en") {
            Self::En
        } else {
            Self::ZhCn
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProxyMode {
    None,
    System,
    Http,
    Ftp,
    Socks5,
}

impl ProxyMode {
    pub const ALL: [Self; 5] = [Self::None, Self::System, Self::Http, Self::Ftp, Self::Socks5];

    pub fn requires_custom_fields(self) -> bool {
        matches!(self, Self::Http | Self::Ftp | Self::Socks5)
    }

    pub fn protocol_tag(self) -> &'static str {
        match self {
            Self::None => "NONE",
            Self::System => "SYSTEM",
            Self::Http => "HTTP",
            Self::Ftp => "FTP",
            Self::Socks5 => "SOCKS5",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PreallocMode {
    Sparse,
    Full,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub language: Language,
    pub theme: ThemeMode,
    pub download_dir: String,
    pub max_down_tasks: usize,
    pub max_up_tasks: usize,
    pub default_threads: u8,
    pub down_limit_on: bool,
    pub down_limit_mb: u32,
    pub up_limit_on: bool,
    pub up_limit_mb: u32,
    pub auto_resume: bool,
    pub sound_notify: bool,
    pub proxy_mode: ProxyMode,
    pub proxy_host: String,
    pub proxy_port: String,
    pub proxy_user: String,
    pub proxy_pass: String,
    pub write_cache_mb: u32,
    pub prealloc_mode: PreallocMode,
}

impl AppSettings {
    pub const THREAD_OPTIONS: [u8; 7] = [1, 2, 4, 8, 16, 24, 32];
    pub const WRITE_CACHE_OPTIONS: [u32; 3] = [16, 64, 128];

    pub fn with_defaults(download_dir: String, language: Language) -> Self {
        Self {
            language,
            theme: ThemeMode::Dark,
            download_dir,
            max_down_tasks: 3,
            max_up_tasks: 3,
            default_threads: 8,
            down_limit_on: false,
            down_limit_mb: 80,
            up_limit_on: false,
            up_limit_mb: 10,
            auto_resume: true,
            sound_notify: true,
            proxy_mode: ProxyMode::None,
            proxy_host: "127.0.0.1".to_string(),
            proxy_port: "7890".to_string(),
            proxy_user: String::new(),
            proxy_pass: String::new(),
            write_cache_mb: 64,
            prealloc_mode: PreallocMode::Sparse,
        }
    }
}

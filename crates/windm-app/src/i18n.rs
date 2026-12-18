use egui::{FontData, FontDefinitions, FontFamily};
use std::sync::Arc;
use windm_core::Language;
use windm_platform::load_system_fonts_for_language;

pub const LUCIDE_FONT_FAMILY: &str = "lucide";

pub fn detect_initial_language() -> Language {
    sys_locale::get_locale()
        .map(|loc| Language::from_system_locale(&loc))
        .unwrap_or(Language::ZhCn)
}

/// Apply locale string to `rust-i18n` and configure `egui::Context` with the
/// active language's primary UI font plus ordered cross-language fallbacks.
pub fn apply_language_and_fonts(ctx: &egui::Context, language: Language) {
    rust_i18n::set_locale(language.locale_code());

    let loaded = load_system_fonts_for_language(language);
    let mut fonts = FontDefinitions::default();

    // Consolas has a large bottom line_gap (~0.19em) and smaller ascent (~0.74em),
    // which causes Monospace text to sit noticeably above vertical center in inputs,
    // badges, and the statusbar, and above Proportional labels on the same row.
    // Shift Consolas and its Monospace CJK fallbacks down together so baselines stay aligned.
    let mono_y_offset_factor = if loaded
        .monospace
        .as_ref()
        .is_some_and(|m| m.name.to_ascii_lowercase().starts_with("consola"))
    {
        0.13
    } else {
        0.0
    };

    let mut prop_keys = Vec::with_capacity(loaded.proportional_chain.len());
    let mut mono_fb_keys = Vec::with_capacity(loaded.proportional_chain.len());
    for (idx, entry) in loaded.proportional_chain.iter().enumerate() {
        let key = format!("windm_sys_prop_{idx}_{}", entry.name);
        let mut fd = FontData::from_owned(entry.bytes.as_ref().clone());
        fd.index = entry.ttc_index;
        if mono_y_offset_factor != 0.0 {
            let mut mono_fd = fd.clone();
            mono_fd.tweak.y_offset_factor = mono_y_offset_factor;
            let fb_key = format!("windm_sys_mono_fb_{idx}_{}", entry.name);
            fonts.font_data.insert(fb_key.clone(), Arc::new(mono_fd));
            mono_fb_keys.push(fb_key);
        }
        fonts.font_data.insert(key.clone(), Arc::new(fd));
        prop_keys.push(key);
    }

    if !prop_keys.is_empty() {
        let prop_family = fonts.families.entry(FontFamily::Proportional).or_default();
        for (idx, key) in prop_keys.iter().enumerate() {
            prop_family.insert(idx, key.clone());
        }

        // Append all proportional CJK/Latin fallbacks to Monospace so paths,
        // filenames, and error messages never render tofu boxes.
        let mono_family = fonts.families.entry(FontFamily::Monospace).or_default();
        let fallbacks = if mono_fb_keys.is_empty() {
            prop_keys
        } else {
            mono_fb_keys
        };
        for key in fallbacks {
            mono_family.push(key);
        }
    }

    if let Some(mono) = loaded.monospace {
        let key = format!("windm_sys_mono_{}", mono.name);
        let mut fd = FontData::from_owned(mono.bytes.as_ref().clone());
        fd.index = mono.ttc_index;
        fd.tweak.y_offset_factor = mono_y_offset_factor;
        fonts.font_data.insert(key.clone(), Arc::new(fd));
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, key);
    }

    // Dedicated Lucide icon font family (static zero-copy slice, persists across locale switches)
    let lucide_key = "windm_lucide_icons".to_string();
    fonts.font_data.insert(
        lucide_key.clone(),
        Arc::new(FontData::from_static(lucide_icons::LUCIDE_FONT_BYTES)),
    );
    fonts
        .families
        .entry(FontFamily::Name(LUCIDE_FONT_FAMILY.into()))
        .or_default()
        .push(lucide_key);

    ctx.set_fonts(fonts);
}

/// Extract `(os error N)` code if present in a Rust `std::io::Error` formatted string.
fn extract_os_error_code(raw: &str) -> Option<&str> {
    let idx = raw.find("os error ")?;
    let rest = &raw[idx + "os error ".len()..];
    let len = rest
        .bytes()
        .take_while(|b| b.is_ascii_digit())
        .count();
    if len > 0 {
        Some(&rest[..len])
    } else {
        None
    }
}

/// Extract the first `(host:port)` or `(target)` context token (excluding `(os error ...)`).
fn extract_target_context(raw: &str) -> Option<String> {
    let mut search = raw;
    while let Some(open) = search.find('(') {
        let after = &search[open + 1..];
        if let Some(close) = after.find(')') {
            let inner = after[..close].trim();
            if !inner.is_empty()
                && !inner.starts_with("os error")
                && !inner.eq_ignore_ascii_case("ETIMEDOUT")
                && (inner.contains(':') || inner.contains('.') || inner.starts_with('/'))
            {
                return Some(inner.to_string());
            }
            search = &after[close + 1..];
        } else {
            break;
        }
    }
    None
}

/// Format an engine/IO error string into the active UI language, stripping any
/// OS-locale-specific `FormatMessage` prose (e.g. Japanese Windows text inside
/// a Chinese/English UI) while preserving technical error codes and host context.
pub fn localize_error_message(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    let lower = trimmed.to_ascii_lowercase();
    let os_code = extract_os_error_code(&lower);
    let target = extract_target_context(trimmed);

    let proto_prefix = if lower.contains("ftp") {
        Some("FTP")
    } else if lower.contains("http") {
        Some("HTTP")
    } else if lower.contains("torrent") || lower.contains("librqbit") || lower.contains("种子") {
        Some("BT")
    } else {
        None
    };

    let reason_key: Option<(&str, Option<&str>)> = if os_code == Some("10060")
        || lower.contains("timed out")
        || lower.contains("timeout")
        || lower.contains("etimedout")
        || trimmed.contains("超时")
        || trimmed.contains("逾時")
    {
        Some(("err_timeout", Some("ETIMEDOUT")))
    } else if os_code == Some("10061")
        || lower.contains("connection refused")
        || lower.contains("econnrefused")
    {
        Some(("err_conn_refused", Some("ECONNREFUSED")))
    } else if os_code == Some("10054")
        || os_code == Some("10053")
        || lower.contains("connection reset")
        || lower.contains("econnreset")
        || lower.contains("broken pipe")
    {
        Some(("err_conn_reset", Some("ECONNRESET")))
    } else if os_code == Some("11001")
        || os_code == Some("11004")
        || lower.contains("failed to lookup")
        || lower.contains("no such host")
        || lower.contains("dns")
    {
        Some(("err_dns_failed", None))
    } else if lower.contains("tls") || lower.contains("certificate") || lower.contains("handshake") || trimmed.contains("协商") {
        Some(("err_tls_failed", None))
    } else if lower.contains("login failed")
        || lower.contains("authentication")
        || lower.contains(" 530")
        || lower.contains("status 401")
        || lower.contains("status 403")
        || trimmed.contains("登录失败")
        || trimmed.contains("鉴权")
    {
        Some(("err_auth_failed", None))
    } else if lower.contains("status 404")
        || lower.contains(" 550")
        || lower.contains("not found")
        || lower.contains("no such file")
    {
        Some(("err_not_found", None))
    } else if os_code == Some("112") || lower.contains("no space") || lower.contains("disk full") {
        Some(("err_disk_full", None))
    } else if os_code == Some("5") || lower.contains("permission denied") {
        Some(("err_permission_denied", None))
    } else if lower.contains("invalid ftp url")
        || lower.contains("invalid url")
        || lower.contains("missing host")
        || trimmed.contains("无效")
        || trimmed.contains("缺少主机名")
    {
        Some(("err_invalid_url", None))
    } else if lower.contains("socks5") || lower.contains("proxy") || trimmed.contains("代理") {
        Some(("err_proxy_failed", None))
    } else if let Some(rest) = lower
        .strip_prefix("server returned http status ")
        .or_else(|| trimmed.strip_prefix("服务端返回错误状态码: "))
    {
        let code = rest.split_whitespace().next().unwrap_or("");
        if !code.is_empty() {
            return format!("HTTP {} ({code})", rust_i18n::t!("err_http_status"));
        }
        Some(("err_http_status", None))
    } else if os_code.is_some()
        || lower.contains("connection failed")
        || trimmed.contains("连接失败")
    {
        Some(("err_network_io", None))
    } else {
        None
    };

    if let Some((key, posix_tag)) = reason_key {
        let mut msg = String::new();
        if let Some(proto) = proto_prefix {
            msg.push_str(proto);
            msg.push(' ');
        }
        msg.push_str(rust_i18n::t!(key).as_ref());
        if let Some(ctx) = target {
            msg.push_str(&format!(" ({ctx})"));
        }
        match (posix_tag, os_code) {
            (Some(tag), Some(code)) => msg.push_str(&format!(" [{tag} / os error {code}]")),
            (Some(tag), None) => msg.push_str(&format!(" [{tag}]")),
            (None, Some(code)) => msg.push_str(&format!(" [os error {code}]")),
            (None, None) => {}
        }
        return msg;
    }

    trimmed.to_string()
}

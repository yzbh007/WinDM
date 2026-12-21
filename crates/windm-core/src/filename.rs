/// Sanitize a candidate filename for Windows filesystems.
/// Strips directory components to prevent path traversal, replaces illegal
/// characters and control characters with `_`, prefixes Windows reserved device
/// names (`CON`, `PRN`, `AUX`, `NUL`, `COM1`..`COM9`, `LPT1`..`LPT9`), and caps length.
pub fn sanitize_filename(raw: &str) -> String {
    let base = raw.trim().rsplit(['/', '\\']).next().unwrap_or("").trim();
    let mut name = base
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            _ => c,
        })
        .collect::<String>()
        .trim_end_matches(['.', ' '])
        .to_string();

    if name.is_empty() {
        return name;
    }

    // Prefix Windows reserved device names (case-insensitive, ignoring extension)
    let stem = name.split('.').next().unwrap_or("");
    if is_windows_reserved_name(stem) {
        name.insert(0, '_');
    }

    // Cap filename length to 200 characters while preserving extension
    const MAX_FILENAME_CHARS: usize = 200;
    if name.chars().count() > MAX_FILENAME_CHARS {
        if let Some(dot_idx) = name.rfind('.')
            && dot_idx > 0
            && name.len() - dot_idx <= 16
        {
            let ext = &name[dot_idx..];
            let keep_stem_chars = MAX_FILENAME_CHARS.saturating_sub(ext.chars().count());
            let stem_trunc: String = name[..dot_idx].chars().take(keep_stem_chars).collect();
            name = format!("{stem_trunc}{ext}");
        } else {
            name = name.chars().take(MAX_FILENAME_CHARS).collect();
        }
        name = name.trim_end_matches(['.', ' ']).to_string();
    }

    name
}

fn is_windows_reserved_name(stem: &str) -> bool {
    let upper = stem.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON"
            | "CONIN$"
            | "CONOUT$"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

/// Percent-decode a string without turning `+` into space (for URL paths and RFC 5987 values).
pub fn percent_decode_path(s: &str) -> String {
    percent_decode_inner(s, false)
}

/// Percent-decode an `application/x-www-form-urlencoded` string (`+` becomes space).
pub fn percent_decode_form(s: &str) -> String {
    percent_decode_inner(s, true)
}

fn percent_decode_inner(s: &str, plus_as_space: bool) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if plus_as_space && bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
                && let Ok(v) = u8::from_str_radix(hex, 16)
            {
                out.push(v);
                i += 3;
                continue;
            }
            out.push(bytes[i]);
            i += 1;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn unquote_header_value(val: &str) -> String {
    let trimmed = val.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        let inner = &trimmed[1..trimmed.len() - 1];
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                if let Some(next) = chars.next() {
                    out.push(next);
                }
            } else {
                out.push(c);
            }
        }
        out
    } else {
        trimmed.to_string()
    }
}

/// Parse an HTTP `Content-Disposition` header value and extract its sanitized filename.
/// Prefers RFC 5987 `filename*=` over `filename=`.
pub fn parse_content_disposition_filename(header_value: &str) -> Option<String> {
    let mut ext_filename: Option<String> = None;
    let mut std_filename: Option<String> = None;

    for part in header_value.split(';') {
        let Some((raw_key, raw_val)) = part.split_once('=') else {
            continue;
        };
        let key = raw_key.trim().to_ascii_lowercase();
        let val = raw_val.trim();
        if val.is_empty() {
            continue;
        }

        if key == "filename*" {
            let unquoted = unquote_header_value(val);
            let encoded = match unquoted.split_once('\'') {
                Some((_, rest)) => match rest.split_once('\'') {
                    Some((_, value_part)) => value_part,
                    None => rest,
                },
                None => unquoted.as_str(),
            };
            let decoded = percent_decode_path(encoded);
            let sanitized = sanitize_filename(&decoded);
            if !sanitized.is_empty() {
                ext_filename = Some(sanitized);
            }
        } else if key == "filename" && std_filename.is_none() {
            let unquoted = unquote_header_value(val);
            let sanitized = sanitize_filename(&unquoted);
            if !sanitized.is_empty() {
                std_filename = Some(sanitized);
            }
        }
    }

    ext_filename.or(std_filename)
}

/// Extract a sanitized filename from a URL.
/// Checks query parameter `response-content-disposition` first, then falls back
/// to the percent-decoded last path segment.
pub fn extract_filename_from_url(raw_url: &str) -> Option<String> {
    let without_fragment = raw_url.split('#').next().unwrap_or(raw_url);
    let (path_part, query_part) = match without_fragment.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (without_fragment, None),
    };

    if let Some(query) = query_part {
        for pair in query.split('&') {
            let Some((raw_key, raw_val)) = pair.split_once('=') else {
                continue;
            };
            if raw_key.trim().eq_ignore_ascii_case("response-content-disposition") {
                let decoded_disp = percent_decode_form(raw_val);
                if let Some(name) = parse_content_disposition_filename(&decoded_disp) {
                    return Some(name);
                }
            }
        }
    }

    let seg = path_part.split(['/', '\\']).rfind(|s| !s.is_empty())?;
    let decoded = percent_decode_path(seg);
    let sanitized = sanitize_filename(&decoded);
    if sanitized.is_empty() { None } else { Some(sanitized) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_huggingface_xet_response_content_disposition() {
        let url = "https://us.aws.cdn.hf.co/xet-bridge-us/6b25b4b8f17ca40c7f2e3967/48802532f4270113d930fc6ded14c9883f234c1891ce3bfcfa73311535818bf5?xip=7S_DHVajeZI&response-content-disposition=inline%3B+filename*%3DUTF-8%27%27Muse-Glimmer-1.5-30B-Uncensored-Q4_K_M.gguf%3B+filename%3D%22Muse-Glimmer-1.5-30B-Uncensored-Q4_K_M.gguf%22%3B&user_id=public";
        assert_eq!(
            extract_filename_from_url(url).as_deref(),
            Some("Muse-Glimmer-1.5-30B-Uncensored-Q4_K_M.gguf")
        );
    }

    #[test]
    fn prefers_rfc5987_filename_star_over_plain_filename() {
        let header = r#"attachment; filename="fallback.bin"; filename*=UTF-8''%E4%B8%AD%E6%96%87+file.gguf"#;
        assert_eq!(
            parse_content_disposition_filename(header).as_deref(),
            Some("中文+file.gguf")
        );
    }

    #[test]
    fn parses_double_encoded_utf8_in_query_param() {
        let url = "https://cdn.example.com/blob/abc123?response-content-disposition=attachment%3B+filename*%3DUTF-8%27%27%25E6%25A8%25A1%25E5%259E%258B.gguf";
        assert_eq!(extract_filename_from_url(url).as_deref(), Some("模型.gguf"));
    }

    #[test]
    fn falls_back_to_percent_decoded_path_segment() {
        let url = "https://example.com/files/my%20model+v1.gguf?token=xyz#top";
        assert_eq!(extract_filename_from_url(url).as_deref(), Some("my model+v1.gguf"));
    }

    #[test]
    fn prevents_path_traversal_and_sanitizes_illegal_chars() {
        let header = r#"attachment; filename="../../evil:name*.exe""#;
        assert_eq!(
            parse_content_disposition_filename(header).as_deref(),
            Some("evil_name_.exe")
        );
    }

    #[test]
    fn rejects_empty_or_dot_filenames() {
        assert_eq!(parse_content_disposition_filename(r#"attachment; filename="..""#), None);
        assert_eq!(parse_content_disposition_filename("inline"), None);
    }
}

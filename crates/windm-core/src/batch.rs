use crate::model::Protocol;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchMode {
    Number,
    Alpha,
}

#[derive(Debug, Clone)]
pub struct BatchSpec {
    pub template: String,
    pub mode: BatchMode,
    pub num_from: u32,
    pub num_to: u32,
    pub num_width: usize,
    pub alpha_from: String,
    pub alpha_to: String,
    pub case_sensitive: bool,
}

impl Default for BatchSpec {
    fn default() -> Self {
        Self {
            template: String::new(),
            mode: BatchMode::Number,
            num_from: 0,
            num_to: 10,
            num_width: 1,
            alpha_from: "a".to_string(),
            alpha_to: "f".to_string(),
            case_sensitive: true,
        }
    }
}

/// Normalize malformed single-slash schemes like `ftp:/host/...` or `https:/host/...`,
/// strip surrounding quotes from Windows "Copy as path", and unwrap `file:///` local paths.
pub fn normalize_download_url(raw: &str) -> String {
    let mut trimmed = raw.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        trimmed = trimmed[1..trimmed.len() - 1].trim();
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("file:///") {
        let rest = &trimmed["file:///".len()..];
        let decoded = rest.replace("%20", " ").replace('/', "\\");
        return decoded;
    }
    for scheme in ["https", "http", "ftps", "ftp"] {
        let prefix = format!("{scheme}:/");
        if lower.starts_with(&prefix) {
            let rest = &trimmed[prefix.len()..];
            let rest_no_slashes = rest.trim_start_matches('/');
            if !rest_no_slashes.is_empty() {
                return format!("{}://{rest_no_slashes}", &trimmed[..scheme.len()].to_ascii_lowercase());
            }
        }
    }
    trimmed.to_string()
}

pub fn detect_protocol(url: &str) -> Option<Protocol> {
    let normalized = normalize_download_url(url);
    let lower = normalized.to_ascii_lowercase();
    let path_without_query = lower.split(['?', '#']).next().unwrap_or(&lower);
    if lower.starts_with("magnet:") {
        Some(Protocol::Magnet)
    } else if path_without_query.ends_with(".torrent") {
        Some(Protocol::Bt)
    } else if lower.starts_with("ftp://") || lower.starts_with("ftps://") {
        Some(Protocol::Ftp)
    } else if lower.starts_with("http://") || lower.starts_with("https://") {
        Some(Protocol::Http)
    } else {
        None
    }
}

fn host_matches_pattern(host: &str, pattern: &str) -> bool {
    let host = host.trim().to_ascii_lowercase();
    let pat = pattern.trim().to_ascii_lowercase();
    if pat.is_empty() || host.is_empty() {
        return false;
    }
    if let Some(suffix) = pat.strip_prefix("*.") {
        host == suffix || host.ends_with(&format!(".{suffix}"))
    } else {
        host == pat
    }
}

fn ext_matches_pattern(ext: &str, pattern: &str) -> bool {
    let ext = ext.trim().to_ascii_lowercase();
    let pat = pattern.trim().to_ascii_lowercase();
    if ext.is_empty() || pat.is_empty() {
        return false;
    }
    if let Some(prefix) = pat.strip_suffix('*') {
        ext.starts_with(prefix)
    } else {
        ext == pat
    }
}

/// Check whether a clipboard string is a downloadable URL (supporting `ftp:/` repair,
/// magnet/torrent pass-through, site exclusions, and file-extension whitelist).
pub fn match_clipboard_download_url(raw: &str, file_types: &str, excluded_sites: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\n') || trimmed.contains('\r') {
        return None;
    }

    let normalized = normalize_download_url(trimmed);
    let lower = normalized.to_ascii_lowercase();

    if lower.starts_with("magnet:?xt=") || lower.starts_with("magnet:") && lower.contains("xt=") {
        return Some(normalized);
    }

    let is_web_or_ftp = lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("ftp://")
        || lower.starts_with("ftps://");
    if !is_web_or_ftp {
        return None;
    }

    // Extract authority (host) and path without query/fragment
    let after_scheme = normalized.split_once("://")?.1;
    let (authority, path_and_query) = match after_scheme.find('/') {
        Some(idx) => (&after_scheme[..idx], &after_scheme[idx..]),
        None => return None,
    };
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    let host = host_port.split(':').next().unwrap_or(host_port);
    if host.is_empty() {
        return None;
    }

    // Site exclusion check
    for site in excluded_sites.split(|c: char| c.is_whitespace() || c == ',' || c == ';') {
        if !site.trim().is_empty() && host_matches_pattern(host, site) {
            return None;
        }
    }

    // Extract filename and extension from path
    let path_only = path_and_query.split(['?', '#']).next().unwrap_or("");
    let filename = path_only.rsplit('/').next().unwrap_or("");
    let (_, ext) = filename.rsplit_once('.')?;
    if ext.is_empty() {
        return None;
    }

    if ext.eq_ignore_ascii_case("torrent") {
        return Some(normalized);
    }

    let matched = file_types
        .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .filter(|p| !p.trim().is_empty())
        .any(|pat| ext_matches_pattern(ext, pat));

    if matched { Some(normalized) } else { None }
}

/// Expand an IDM-style `*` wildcard template into a list of concrete URLs.
/// Caps numeric range at 201 items (same as prototype `from + 200`) to prevent accidental UI freeze.
pub fn expand_batch_urls(spec: &BatchSpec) -> Vec<String> {
    let tpl = spec.template.trim();
    if !tpl.contains('*') {
        return Vec::new();
    }

    let mut out = Vec::new();
    match spec.mode {
        BatchMode::Number => {
            let from = spec.num_from;
            let to = spec.num_to.clamp(from, from.saturating_add(200));
            let width = spec.num_width.clamp(1, 10);
            for i in from..=to {
                let token = format!("{i:0width$}");
                out.push(tpl.replacen('*', &token, 1));
            }
        }
        BatchMode::Alpha => {
            let mut a = spec.alpha_from.chars().next().unwrap_or('a');
            let mut b = spec.alpha_to.chars().next().unwrap_or('f');
            if !spec.case_sensitive {
                a = a.to_ascii_lowercase();
                b = b.to_ascii_lowercase();
            }
            let start = a as u32;
            let end = b as u32;
            if start <= end && end - start <= 52 {
                for code in start..=end {
                    if let Some(ch) = char::from_u32(code)
                        && ch.is_ascii_alphabetic()
                    {
                        let mut buf = [0u8; 4];
                        let s = ch.encode_utf8(&mut buf);
                        out.push(tpl.replacen('*', s, 1));
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_batch_with_padding() {
        let spec = BatchSpec {
            template: "https://example.com/img*.jpg".to_string(),
            mode: BatchMode::Number,
            num_from: 1,
            num_to: 3,
            num_width: 3,
            ..Default::default()
        };
        assert_eq!(
            expand_batch_urls(&spec),
            vec![
                "https://example.com/img001.jpg",
                "https://example.com/img002.jpg",
                "https://example.com/img003.jpg",
            ]
        );
    }

    #[test]
    fn alpha_batch_case_modes() {
        let spec = BatchSpec {
            template: "https://example.com/pack_*.zip".to_string(),
            mode: BatchMode::Alpha,
            alpha_from: "A".to_string(),
            alpha_to: "C".to_string(),
            case_sensitive: true,
            ..Default::default()
        };
        assert_eq!(
            expand_batch_urls(&spec),
            vec![
                "https://example.com/pack_A.zip",
                "https://example.com/pack_B.zip",
                "https://example.com/pack_C.zip",
            ]
        );
    }

    #[test]
    fn protocol_detection() {
        assert_eq!(detect_protocol("https://a.com/x.iso"), Some(Protocol::Http));
        assert_eq!(detect_protocol("ftps://a.com/x.tar"), Some(Protocol::Ftp));
        assert_eq!(detect_protocol("ftp:/a.com/x.tar"), Some(Protocol::Ftp));
        assert_eq!(detect_protocol("magnet:?xt=urn:btih:abc"), Some(Protocol::Magnet));
        assert_eq!(detect_protocol("https://a.com/x.torrent"), Some(Protocol::Bt));
        assert_eq!(detect_protocol("https://a.com/x.torrent?token=123#top"), Some(Protocol::Bt));
        assert_eq!(detect_protocol("\"D:\\downloads\\ubuntu.torrent\""), Some(Protocol::Bt));
        assert_eq!(normalize_download_url("\"D:\\a\\b.torrent\""), "D:\\a\\b.torrent");
        assert_eq!(normalize_download_url("file:///D:/my%20torrents/a.torrent"), "D:\\my torrents\\a.torrent");
    }

    #[test]
    fn clipboard_url_matching_and_normalization() {
        let types = crate::settings::default_clipboard_file_types();
        let excluded = crate::settings::default_clipboard_excluded_sites();

        assert_eq!(
            match_clipboard_download_url(
                "ftp:/ftp.ddbj.nig.ac.jp/software/dfast/cog.tar.gz",
                &types,
                &excluded,
            ),
            Some("ftp://ftp.ddbj.nig.ac.jp/software/dfast/cog.tar.gz".to_string())
        );
        assert_eq!(
            match_clipboard_download_url(
                "https://example.com/files/archive.001?token=123",
                &types,
                &excluded,
            ),
            Some("https://example.com/files/archive.001?token=123".to_string())
        );
        assert_eq!(
            match_clipboard_download_url("https://example.com/docs/index.html", &types, &excluded),
            None
        );
        assert_eq!(
            match_clipboard_download_url("https://download.windowsupdate.com/patch.exe", &types, &excluded),
            None
        );
        assert_eq!(
            match_clipboard_download_url(
                "magnet:?xt=urn:btih:9F86D081884C7D659A2FEAA0C55AD015A3BF4F1B",
                &types,
                &excluded,
            ),
            Some("magnet:?xt=urn:btih:9F86D081884C7D659A2FEAA0C55AD015A3BF4F1B".to_string())
        );
    }
}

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
            template: "ftp://ftp.jaist.ac.jp/pub/apache/age/*.1.0/apache-age-1.1.0-src.tar.gz".to_string(),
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

pub fn detect_protocol(url: &str) -> Option<Protocol> {
    let lower = url.trim().to_ascii_lowercase();
    if lower.starts_with("magnet:") {
        Some(Protocol::Magnet)
    } else if lower.ends_with(".torrent") {
        Some(Protocol::Bt)
    } else if lower.starts_with("ftp://") || lower.starts_with("ftps://") {
        Some(Protocol::Ftp)
    } else if lower.starts_with("http://") || lower.starts_with("https://") {
        Some(Protocol::Http)
    } else {
        None
    }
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
            let width = spec.num_width.clamp(1, 8);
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
        assert_eq!(detect_protocol("magnet:?xt=urn:btih:abc"), Some(Protocol::Magnet));
        assert_eq!(detect_protocol("https://a.com/x.torrent"), Some(Protocol::Bt));
    }
}

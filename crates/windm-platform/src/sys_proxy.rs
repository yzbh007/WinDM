#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemProxyInfo {
    pub host: String,
    pub port: u16,
    pub bypass: Vec<String>,
}

/// Parse a Windows `ProxyOverride` registry string (semicolon-separated patterns like
/// `"localhost;127.*;*.lan;<local>"`).
pub fn parse_proxy_override(raw: &str) -> Vec<String> {
    raw.split(';')
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Parse a Windows `ProxyServer` registry string (e.g. `"127.0.0.1:7890"` or
/// `"http=127.0.0.1:7890;https=127.0.0.1:7891"`) into `(host, port)`.
pub fn parse_proxy_server_string(raw: &str) -> Option<(String, u16)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let candidate = if trimmed.contains('=') {
        let mut https_val = None;
        let mut http_val = None;
        for part in trimmed.split(';') {
            let part = part.trim();
            if let Some((k, v)) = part.split_once('=') {
                let key = k.trim().to_ascii_lowercase();
                if key == "https" {
                    https_val = Some(v.trim());
                } else if key == "http" {
                    http_val = Some(v.trim());
                }
            }
        }
        https_val.or(http_val)?
    } else {
        trimmed
    };

    let stripped = candidate
        .strip_prefix("http://")
        .or_else(|| candidate.strip_prefix("https://"))
        .unwrap_or(candidate);

    let (host, port_s) = stripped.rsplit_once(':')?;
    let host = host.trim().trim_matches(|c| c == '[' || c == ']');
    if host.is_empty() {
        return None;
    }
    let port = port_s.trim().parse::<u16>().ok()?;
    Some((host.to_string(), port))
}

#[cfg(windows)]
mod imp {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD, REG_SZ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
    };
    use windows::core::PCWSTR;

    use super::{SystemProxyInfo, parse_proxy_override, parse_proxy_server_string};

    unsafe fn query_reg_string(hkey: HKEY, name: &str) -> Option<String> {
        let name_w: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let mut buf_len: u32 = 0;
        let mut str_type = REG_SZ;
        let query_len = unsafe {
            RegQueryValueExW(
                hkey,
                PCWSTR(name_w.as_ptr()),
                None,
                Some(&mut str_type),
                None,
                Some(&mut buf_len),
            )
        };
        if query_len.is_err() || buf_len == 0 || buf_len > 8192 {
            return None;
        }
        let mut buf = vec![0u16; (buf_len as usize).div_ceil(2)];
        let query_val = unsafe {
            RegQueryValueExW(
                hkey,
                PCWSTR(name_w.as_ptr()),
                None,
                Some(&mut str_type),
                Some(buf.as_mut_ptr().cast()),
                Some(&mut buf_len),
            )
        };
        if query_val.is_err() {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..end]))
    }

    /// Read the current user's Windows system HTTP proxy and bypass list from Internet Settings.
    /// Returns `None` when system proxy is disabled or unparseable.
    pub fn resolve_system_proxy() -> Option<SystemProxyInfo> {
        let subkey: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let mut hkey = HKEY::default();
        if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(subkey.as_ptr()), Some(0), KEY_READ, &mut hkey) }.is_err() {
            return None;
        }

        let result = (|| {
            let enable_name: Vec<u16> = "ProxyEnable".encode_utf16().chain(std::iter::once(0)).collect();
            let mut val_type = REG_DWORD;
            let mut enable: u32 = 0;
            let mut enable_len = std::mem::size_of::<u32>() as u32;
            let ok = unsafe {
                RegQueryValueExW(
                    hkey,
                    PCWSTR(enable_name.as_ptr()),
                    None,
                    Some(&mut val_type),
                    Some((&mut enable as *mut u32).cast()),
                    Some(&mut enable_len),
                )
            };
            if ok.is_err() || enable == 0 {
                return None;
            }

            let raw = unsafe { query_reg_string(hkey, "ProxyServer")? };
            let (host, port) = parse_proxy_server_string(&raw)?;
            let bypass = unsafe { query_reg_string(hkey, "ProxyOverride") }
                .map(|s| parse_proxy_override(&s))
                .unwrap_or_default();
            Some(SystemProxyInfo { host, port, bypass })
        })();

        unsafe {
            let _ = RegCloseKey(hkey);
        }
        result
    }
}

#[cfg(not(windows))]
mod imp {
    use super::SystemProxyInfo;

    pub fn resolve_system_proxy() -> Option<SystemProxyInfo> {
        None
    }
}

pub use imp::resolve_system_proxy;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_windows_proxy_server_formats() {
        assert_eq!(
            parse_proxy_server_string("127.0.0.1:7890"),
            Some(("127.0.0.1".into(), 7890))
        );
        assert_eq!(
            parse_proxy_server_string("http=127.0.0.1:8080;https=127.0.0.1:8443"),
            Some(("127.0.0.1".into(), 8443))
        );
        assert_eq!(
            parse_proxy_server_string("http=proxy.local:3128;ftp=proxy.local:2121"),
            Some(("proxy.local".into(), 3128))
        );
        assert_eq!(parse_proxy_server_string(""), None);
        assert_eq!(parse_proxy_server_string("invalid"), None);
    }

    #[test]
    fn parses_proxy_override_list() {
        assert_eq!(
            parse_proxy_override("localhost; 127.*; *.LAN; <local>;"),
            vec!["localhost", "127.*", "*.lan", "<local>"]
        );
    }
}

const DPAPI_PREFIX: &str = "dpapi:";

#[cfg(windows)]
mod imp {
    use base64::Engine as _;
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };

    use super::DPAPI_PREFIX;

    pub fn protect_secret(plaintext: &str) -> String {
        if plaintext.is_empty() || plaintext.starts_with(DPAPI_PREFIX) {
            return plaintext.to_string();
        }
        let bytes = plaintext.as_bytes();
        let input = CRYPT_INTEGER_BLOB {
            cbData: bytes.len() as u32,
            pbData: bytes.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB::default();
        let ok = unsafe {
            CryptProtectData(
                &input,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok.is_err() || output.pbData.is_null() {
            return plaintext.to_string();
        }
        let encoded = unsafe {
            let slice = std::slice::from_raw_parts(output.pbData, output.cbData as usize);
            let s = base64::engine::general_purpose::STANDARD.encode(slice);
            let _ = LocalFree(Some(HLOCAL(output.pbData.cast())));
            s
        };
        format!("{DPAPI_PREFIX}{encoded}")
    }

    pub fn unprotect_secret(stored: &str) -> String {
        let Some(b64) = stored.strip_prefix(DPAPI_PREFIX) else {
            // Legacy plaintext value — return as-is and it will be encrypted on next save.
            return stored.to_string();
        };
        let Ok(raw) = base64::engine::general_purpose::STANDARD.decode(b64) else {
            return String::new();
        };
        let input = CRYPT_INTEGER_BLOB {
            cbData: raw.len() as u32,
            pbData: raw.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB::default();
        let ok = unsafe {
            CryptUnprotectData(
                &input,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok.is_err() || output.pbData.is_null() {
            return String::new();
        }
        unsafe {
            let slice = std::slice::from_raw_parts(output.pbData, output.cbData as usize);
            let text = String::from_utf8_lossy(slice).into_owned();
            let _ = LocalFree(Some(HLOCAL(output.pbData.cast())));
            text
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn protect_secret(plaintext: &str) -> String {
        plaintext.to_string()
    }

    pub fn unprotect_secret(stored: &str) -> String {
        stored.to_string()
    }
}

pub use imp::{protect_secret, unprotect_secret};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpapi_roundtrip_and_legacy_passthrough() {
        assert_eq!(protect_secret(""), "");
        assert_eq!(unprotect_secret(""), "");
        assert_eq!(unprotect_secret("legacy_plain"), "legacy_plain");

        let enc = protect_secret("s3cr3t!密码");
        #[cfg(windows)]
        {
            assert!(enc.starts_with(DPAPI_PREFIX));
            assert_ne!(enc, "s3cr3t!密码");
            // Idempotent when called on already-encrypted value
            assert_eq!(protect_secret(&enc), enc);
        }
        assert_eq!(unprotect_secret(&enc), "s3cr3t!密码");
    }
}

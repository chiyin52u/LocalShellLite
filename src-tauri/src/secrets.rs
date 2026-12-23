//! Protect secrets with Windows DPAPI for the current user.
//! Ciphertext is what gets stored. Plaintext is never written to disk.

#[cfg(windows)]
mod windows_dpapi {
    use windows_sys::Win32::Foundation::{LocalFree, HLOCAL};
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    pub fn protect(plain: &[u8]) -> Result<Vec<u8>, String> {
        crypt(plain, true)
    }

    pub fn unprotect(cipher: &[u8]) -> Result<Vec<u8>, String> {
        crypt(cipher, false)
    }

    fn crypt(input: &[u8], protect: bool) -> Result<Vec<u8>, String> {
        if input.is_empty() {
            return Err("敏感数据为空".into());
        }
        let source = CRYPT_INTEGER_BLOB {
            cbData: input.len() as u32,
            pbData: input.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        let ok = unsafe {
            if protect {
                CryptProtectData(
                    &source,
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                )
            } else {
                CryptUnprotectData(
                    &source,
                    std::ptr::null_mut(),
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                )
            }
        };
        if ok == 0 || output.pbData.is_null() {
            return Err("无法用当前 Windows 用户保护敏感数据".into());
        }
        let bytes =
            unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
        unsafe {
            LocalFree(output.pbData as HLOCAL);
        }
        Ok(bytes)
    }
}

#[cfg(windows)]
pub fn protect(plain: &str) -> Result<Vec<u8>, String> {
    windows_dpapi::protect(plain.as_bytes())
}

#[cfg(windows)]
pub fn unprotect(cipher: &[u8]) -> Result<String, String> {
    let bytes = windows_dpapi::unprotect(cipher)?;
    String::from_utf8(bytes).map_err(|_| "敏感数据已损坏".into())
}

#[cfg(not(windows))]
pub fn protect(_plain: &str) -> Result<Vec<u8>, String> {
    Err("当前系统不支持 Windows DPAPI".into())
}

#[cfg(not(windows))]
pub fn unprotect(_cipher: &[u8]) -> Result<String, String> {
    Err("当前系统不支持 Windows DPAPI".into())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn dpapi_roundtrip_hides_plaintext() {
        let secret = "test-secret-value";
        let sealed = protect(secret).expect("protect");
        assert_ne!(sealed, secret.as_bytes());
        assert!(!sealed.windows(secret.len()).any(|w| w == secret.as_bytes()));
        assert_eq!(unprotect(&sealed).expect("unprotect"), secret);
    }
}

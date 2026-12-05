//! Secrets at rest, encrypted with Windows DPAPI (TCASVS V3.3.3): only this
//! Windows account on this PC can decrypt them, and the key is the user's
//! own, kept by Windows. A copied file is useless on another account or PC.
//!
//! https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata
//! https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptunprotectdata

/// Mixed into the encryption so another program running as the same user
/// can't decrypt the file with a bare CryptUnprotectData call.
const ENTROPY: &[u8] = b"io.github.mythicdrop.autopredictions/twitch-token/v1";

#[cfg(windows)]
mod imp {
    use super::ENTROPY;
    use std::io::{Error, Result};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    fn blob(bytes: &[u8]) -> Result<CRYPT_INTEGER_BLOB> {
        let len = u32::try_from(bytes.len()).map_err(|_| Error::other("secret too large"))?;
        // DPAPI only reads input blobs; the cast to *mut is the API's shape.
        Ok(CRYPT_INTEGER_BLOB { cbData: len, pbData: bytes.as_ptr().cast_mut() })
    }

    /// Copies DPAPI's output and frees it with LocalFree, as the docs require.
    fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        // SAFETY: on success DPAPI returns `cbData` bytes at `pbData`,
        // allocated with LocalAlloc; we copy them, then free them once.
        unsafe {
            let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
            LocalFree(out.pbData.cast());
            bytes
        }
    }

    pub fn protect(plain: &[u8]) -> Result<Vec<u8>> {
        let (input, entropy) = (blob(plain)?, blob(ENTROPY)?);
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        // SAFETY: every pointer is valid for the call; no prompt (UI_FORBIDDEN).
        let ok = unsafe {
            CryptProtectData(&input, std::ptr::null(), &entropy, std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        };
        if ok == 0 {
            return Err(Error::last_os_error());
        }
        Ok(take(out))
    }

    pub fn unprotect(sealed: &[u8]) -> Result<Vec<u8>> {
        let (input, entropy) = (blob(sealed)?, blob(ENTROPY)?);
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        // SAFETY: as above; the description out-pointer is not requested.
        let ok = unsafe {
            CryptUnprotectData(&input, std::ptr::null_mut(), &entropy, std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        };
        if ok == 0 {
            return Err(Error::last_os_error());
        }
        Ok(take(out))
    }
}

/// Elsewhere (the app ships for Windows only) the bytes pass through, so the
/// core still builds and tests on other systems.
#[cfg(not(windows))]
mod imp {
    pub fn protect(plain: &[u8]) -> std::io::Result<Vec<u8>> {
        let _ = super::ENTROPY;
        Ok(plain.to_vec())
    }
    pub fn unprotect(sealed: &[u8]) -> std::io::Result<Vec<u8>> {
        Ok(sealed.to_vec())
    }
}

pub use imp::{protect, unprotect};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_hides_the_plaintext() {
        let plain = br#"{"access_token":"abc123","refresh_token":"def456"}"#;
        let sealed = protect(plain).unwrap();
        assert_eq!(unprotect(&sealed).unwrap(), plain);
        #[cfg(windows)]
        assert!(!sealed.windows(6).any(|w| w == b"abc123"), "token visible in the sealed bytes");
    }

    #[cfg(windows)]
    #[test]
    fn tampered_data_is_refused() {
        let mut sealed = protect(b"secret").unwrap();
        let last = sealed.len() - 1;
        sealed[last] ^= 1;
        assert!(unprotect(&sealed).is_err());
    }
}

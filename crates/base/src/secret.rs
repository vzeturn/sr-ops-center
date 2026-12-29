//! Passwords and addresses of other systems. They are stored in a form that only this server can read: a stolen copy of the
//! data does not give them away, and after a move to another server they are typed in again.

use crate::Result;

#[cfg(windows)]
mod way {
    use crate::Result;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_LOCAL_MACHINE, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData},
    };

    const PRODUCT: &[u8] = b"SR Ops Center";

    fn blob(b: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr().cast_mut() }
    }

    fn turn(from: &[u8], call: impl Fn(&CRYPT_INTEGER_BLOB, &CRYPT_INTEGER_BLOB, &mut CRYPT_INTEGER_BLOB) -> i32) -> Result<Vec<u8>> {
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
        if call(&blob(from), &blob(PRODUCT), &mut out) == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        if out.pbData.is_null() {
            return Ok(Vec::new());
        }
        // SAFETY: Windows filled `out` with memory of that length; it is copied before it is given back.
        unsafe {
            let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
            LocalFree(out.pbData.cast());
            Ok(bytes)
        }
    }

    // The service and the web program have two accounts, so the key is the one of the server and not of an account.
    // The rights on the data folder keep other accounts of the server away from what is sealed.
    pub fn seal(plain: &[u8]) -> Result<Vec<u8>> {
        // SAFETY: both inputs live during the call, the other pointers may be null.
        turn(plain, |from, more, out| unsafe {
            CryptProtectData(from, null(), more, null(), null(), CRYPTPROTECT_LOCAL_MACHINE | CRYPTPROTECT_UI_FORBIDDEN, out)
        })
    }
    pub fn open(sealed: &[u8]) -> Result<Vec<u8>> {
        // SAFETY: as above.
        turn(sealed, |from, more, out| unsafe { CryptUnprotectData(from, null_mut(), more, null(), null(), CRYPTPROTECT_UI_FORBIDDEN, out) })
    }
}

/// Other systems only serve for writing and testing the product: nothing is protected there, and nothing pretends to be.
#[cfg(not(windows))]
mod way {
    use crate::{Result, anyhow};

    const MARK: &[u8] = b"not protected on this system:";

    pub fn seal(plain: &[u8]) -> Result<Vec<u8>> {
        Ok([MARK, plain].concat())
    }
    pub fn open(sealed: &[u8]) -> Result<Vec<u8>> {
        sealed.strip_prefix(MARK).map(<[u8]>::to_vec).ok_or_else(|| anyhow!("sealed by another system"))
    }
}

pub fn seal(plain: &str) -> Result<Vec<u8>> {
    way::seal(plain.as_bytes())
}

pub fn open(sealed: &[u8]) -> Result<String> {
    Ok(String::from_utf8(way::open(sealed)?)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_sealed_can_be_read_here_and_not_when_it_was_changed() {
        let sealed = seal("mật khẩu").unwrap();
        assert_eq!(open(&sealed).unwrap(), "mật khẩu");
        #[cfg(windows)]
        assert!(!sealed.windows(4).any(|w| w == "kh\u{1ea9}".as_bytes()), "it does not stand in it");
        let mut other = sealed;
        other[0] ^= 1;
        assert!(open(&other).is_err());
        assert!(open(b"").is_err());
    }
}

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

/// Other systems only serve for writing, testing and showing the product. There a key of its own, in a file that only the account of
/// the product reads and that is not in the data folder, seals what a person types in.
#[cfg(not(windows))]
mod way {
    use crate::{Result, anyhow, bail};
    use aws_lc_rs::aead::{AES_256_GCM, Aad, NONCE_LEN, Nonce, RandomizedNonceKey};
    use std::{
        fs,
        io::{ErrorKind, Write},
        os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
        path::{Path, PathBuf},
    };

    const PRODUCT: &[u8] = b"SR Ops Center";
    const LONG: usize = 32;

    fn path() -> Result<PathBuf> {
        match std::env::var_os("SR_OPS_KEY_FILE") {
            Some(p) => Ok(p.into()),
            None => Ok(std::env::home_dir().ok_or_else(|| anyhow!("no home folder for the key"))?.join(".config/sr-ops-center/key")),
        }
    }

    /// Two programs may start at once: the key is written aside, and only the first one gets its place.
    fn make(path: &Path) -> Result<()> {
        let folder = path.parent().ok_or_else(|| anyhow!("no folder for the key"))?;
        fs::DirBuilder::new().recursive(true).mode(0o700).create(folder)?;
        let mut key = [0u8; LONG];
        getrandom::fill(&mut key).map_err(|e| anyhow!("{e}"))?;
        let mut name = [0u8; 8];
        getrandom::fill(&mut name).map_err(|e| anyhow!("{e}"))?;
        let aside = path.with_extension(u64::from_ne_bytes(name).to_string());
        let mut file = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&aside)?;
        let placed = file.write_all(&key).and_then(|()| file.sync_all()).and_then(|()| fs::hard_link(&aside, path));
        fs::remove_file(&aside)?;
        match placed {
            Err(e) if e.kind() != ErrorKind::AlreadyExists => Err(e.into()),
            _ => Ok(()),
        }
    }

    fn key(path: &Path) -> Result<RandomizedNonceKey> {
        if fs::metadata(path)?.permissions().mode() & 0o077 != 0 {
            bail!("other accounts can read the key of the secrets");
        }
        RandomizedNonceKey::new(&AES_256_GCM, &fs::read(path)?).map_err(|_| anyhow!("the key of the secrets is damaged"))
    }

    pub fn seal(plain: &[u8]) -> Result<Vec<u8>> {
        let path = path()?;
        if !path.exists() {
            make(&path)?;
        }
        let mut text = plain.to_vec();
        let nonce = key(&path)?.seal_in_place_append_tag(Aad::from(PRODUCT), &mut text).map_err(|_| anyhow!("not sealed"))?;
        Ok([nonce.as_ref().as_slice(), &text].concat())
    }

    pub fn open(sealed: &[u8]) -> Result<Vec<u8>> {
        let (nonce, text) = sealed.split_at_checked(NONCE_LEN).ok_or_else(|| anyhow!("sealed by another system"))?;
        let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| anyhow!("sealed by another system"))?;
        let mut text = text.to_vec();
        let plain = key(&path()?)?.open_in_place(nonce, Aad::from(PRODUCT), &mut text).map_err(|_| anyhow!("sealed by another system"))?;
        Ok(plain.to_vec())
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
        assert!(!sealed.windows(4).any(|w| w == "kh\u{1ea9}".as_bytes()), "it does not stand in it");
        let mut other = sealed;
        other[0] ^= 1;
        assert!(open(&other).is_err());
        assert!(open(b"").is_err());
    }
}

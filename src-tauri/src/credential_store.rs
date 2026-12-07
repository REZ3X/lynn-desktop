use serde::{de::DeserializeOwned, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

pub struct CredentialStore {
    dir: PathBuf,
    _lock: File,
}

impl CredentialStore {
    pub fn open(dir: &Path) -> Result<Self, String> {
        let unavailable = "Lynn’s local connection storage is unavailable.";
        fs::create_dir_all(dir).map_err(|_| unavailable)?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(dir.join("chatgpt-session.lock"))
            .map_err(|_| unavailable)?;
        lock.try_lock()
            .map_err(|_| "Another Lynn window is using the ChatGPT connection.")?;
        Ok(Self {
            dir: dir.to_owned(),
            _lock: lock,
        })
    }

    pub fn load<T: DeserializeOwned>(&self) -> Result<Option<T>, String> {
        let sealed = match fs::read(self.dir.join("chatgpt-session.dpapi")) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err("Could not read Lynn’s saved connection.".into()),
        };
        let unsealed =
            transform(&sealed, false).map_err(|_| "Could not unlock Lynn’s saved connection.")?;
        serde_json::from_slice(&unsealed)
            .map(Some)
            .map_err(|_| "Lynn’s saved connection could not be read.".into())
    }

    pub fn save(&self, value: &impl Serialize) -> Result<(), String> {
        let error = "Could not save Lynn’s protected connection.";
        let bytes = Zeroizing::new(serde_json::to_vec(value).map_err(|_| error)?);
        let sealed = transform(&bytes, true).map_err(|_| error)?;
        let mut temp = tempfile::NamedTempFile::new_in(&self.dir).map_err(|_| error)?;
        temp.write_all(&sealed)
            .and_then(|_| temp.as_file().sync_all())
            .map_err(|_| error)?;
        temp.persist(self.dir.join("chatgpt-session.dpapi"))
            .map_err(|_| error)?;
        Ok(())
    }

    pub fn remove(&self) -> Result<(), String> {
        match fs::remove_file(self.dir.join("chatgpt-session.dpapi")) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err("Could not remove Lynn’s saved connection.".into()),
        }
    }
}

#[cfg(windows)]
fn transform(bytes: &[u8], seal: bool) -> io::Result<Zeroizing<Vec<u8>>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    use zeroize::Zeroize;

    let mut input = Zeroizing::new(bytes.to_vec());
    let input = CRYPT_INTEGER_BLOB {
        cbData: input
            .len()
            .try_into()
            .map_err(|_| io::ErrorKind::InvalidInput)?,
        pbData: input.as_mut_ptr(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // Keep DPAPI scoped to the current Windows user and suppress OS prompts.
    let ok = unsafe {
        if seal {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    if output.pbData.is_null() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    // DPAPI owns this allocation until LocalFree. Wipe its plaintext copy first.
    unsafe {
        let bytes = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let copy = Zeroizing::new(bytes.to_vec());
        bytes.zeroize();
        LocalFree(output.pbData.cast());
        Ok(copy)
    }
}

#[cfg(not(windows))]
fn transform(_: &[u8], _: bool) -> io::Result<Zeroizing<Vec<u8>>> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn replaces_and_reopens_protected_credentials() {
        let replacement = "replacement-test-record";
        let dir = tempfile::tempdir().unwrap();
        let store = CredentialStore::open(dir.path()).unwrap();
        assert!(store.load::<String>().unwrap().is_none());
        store.save(&"old-test-record").unwrap();
        store.save(&replacement).unwrap();
        let ciphertext = fs::read(dir.path().join("chatgpt-session.dpapi")).unwrap();
        assert!(!ciphertext
            .windows(replacement.len())
            .any(|bytes| bytes == replacement.as_bytes()));
        drop(store);

        let reopened = CredentialStore::open(dir.path()).unwrap();
        assert_eq!(
            reopened.load::<String>().unwrap().as_deref(),
            Some(replacement)
        );
        reopened.remove().unwrap();
        assert!(reopened.load::<String>().unwrap().is_none());
    }
}

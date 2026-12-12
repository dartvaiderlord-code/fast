// SPDX-License-Identifier: MPL-2.0
//! Native-only, opt-in password storage. The whole record set (including
//! origins and user names) is sealed for the Windows user. Never fall back
//! to clear text when the profile, DPAPI, or a previous file is unavailable.
use std::io;
use std::path::{Path, PathBuf};
use zeroize::{Zeroize, Zeroizing};

#[cfg(windows)]
fn protect(bytes: &[u8], encrypt: bool) -> io::Result<Zeroizing<Vec<u8>>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };
    let blob = |b: &[u8]| CRYPT_INTEGER_BLOB {
        cbData: b.len() as u32,
        pbData: b.as_ptr().cast_mut(),
    };
    let entropy = blob(b"Nautilus/vault/v1");
    let input = blob(bytes);
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: DPAPI reads both input slices synchronously and allocates the
    // result with LocalAlloc. Copy it once, erase the original and free it.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &input,
                null(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        if output.pbData.is_null() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let raw = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let copy = Zeroizing::new(raw.to_vec());
        raw.zeroize();
        LocalFree(output.pbData.cast());
        Ok(copy)
    }
}

#[cfg(not(windows))]
fn protect(_: &[u8], _: bool) -> io::Result<Zeroizing<Vec<u8>>> {
    Err(io::ErrorKind::Unsupported.into())
}

type Record = (String, String, String);
pub(super) struct Vault {
    file: PathBuf,
    version: Option<Vec<u8>>,
    pub records: Vec<Record>,
}

impl Drop for Vault {
    fn drop(&mut self) {
        for (_, _, password) in &mut self.records {
            password.zeroize();
        }
    }
}

fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match std::fs::metadata(path) {
        Ok(meta) if meta.len() <= 4 * 1024 * 1024 => std::fs::read(path).map(Some),
        Ok(_) => Err(io::ErrorKind::InvalidData.into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

impl Vault {
    pub fn open(profile: Option<&Path>) -> io::Result<Self> {
        if !cfg!(windows) {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let file = profile
            .ok_or(io::ErrorKind::NotFound)?
            .join("passwords.dpapi");
        let version = read(&file)?;
        let records = match &version {
            Some(bytes) => serde_json::from_slice(&protect(bytes, false)?)?,
            None => Vec::new(),
        };
        Ok(Self {
            file,
            version,
            records,
        })
    }

    fn persist(&mut self) -> io::Result<()> {
        if read(&self.file)? != self.version {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let data = Zeroizing::new(serde_json::to_vec(&self.records)?);
        if data.len() > 3 * 1024 * 1024 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let encrypted = protect(&data, true)?;
        crate::nautilus::write_profile_file(&self.file, &encrypted)?;
        self.version = Some(encrypted.to_vec());
        Ok(())
    }

    pub fn save(&mut self, origin: String, login: String, password: String) -> io::Result<()> {
        if let Some(i) = self
            .records
            .iter()
            .position(|r| r.0 == origin && r.1 == login)
        {
            let mut previous = std::mem::replace(&mut self.records[i].2, password);
            let result = self.persist();
            if result.is_err() {
                std::mem::swap(&mut self.records[i].2, &mut previous);
            }
            previous.zeroize();
            result
        } else {
            self.records.push((origin, login, password));
            let result = self.persist();
            if result.is_err()
                && let Some(mut record) = self.records.pop()
            {
                record.2.zeroize();
            }
            result
        }
    }

    pub fn delete(&mut self, index: usize) -> io::Result<()> {
        let mut old = self.records.remove(index);
        match self.persist() {
            Ok(()) => {
                old.2.zeroize();
                Ok(())
            }
            Err(e) => {
                self.records.insert(index, old);
                Err(e)
            }
        }
    }
}

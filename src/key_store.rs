use std::io::{self, Write};
use std::path::Path;
use std::ptr::{null, null_mut};

use anyhow::{bail, Context, Result};
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};

pub fn load(path: &Path) -> Result<Option<String>> {
    let encrypted = match std::fs::read(path) {
        Ok(data) => data,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).context("Could not read the encrypted Gemini key"),
    };
    let key = String::from_utf8(dpapi(&encrypted, false)?)
        .map_err(|_| anyhow::anyhow!("The stored Gemini key is damaged"))?;
    Ok(Some(key))
}

pub fn save(path: &Path, key: &str) -> Result<()> {
    let key = key.trim();
    if key.is_empty() {
        bail!("Enter a Gemini API key before saving it.");
    }
    let encrypted = dpapi(key.as_bytes(), true)?;
    let folder = path
        .parent()
        .context("The local key folder is unavailable")?;
    std::fs::create_dir_all(folder)?;
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    file.write_all(&encrypted)?;
    file.persist(path)
        .context("Could not save the encrypted Gemini key")?;
    Ok(())
}

pub fn forget(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).context("Could not delete the encrypted Gemini key"),
    }
}

fn dpapi(input: &[u8], encrypt: bool) -> Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(input.len()).context("The Gemini key data is too large")?,
        // DPAPI takes a const input blob even though its data field is a mutable pointer.
        pbData: input.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // DPAPI owns the output allocation and requires LocalFree. No machine-wide flag is used.
    unsafe {
        let result = if encrypt {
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
        };
        if result == 0 {
            return Err(io::Error::last_os_error())
                .context("Windows could not access the local key protection");
        }
        if output.pbData.is_null() {
            bail!("Windows returned an empty protected key");
        }
        let bytes = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let result = bytes.to_vec();
        if !encrypt {
            for byte in bytes {
                std::ptr::write_volatile(byte, 0);
            }
        }
        LocalFree(output.pbData.cast());
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires a Windows user profile with DPAPI access"]
    fn stores_only_ciphertext_and_can_forget_key() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("gemini-key.dpapi");
        let sample = "test-key-fixture-not-a-real-gemini-credential";
        assert_eq!(load(&path).unwrap(), None);
        save(&path, sample).unwrap();
        let encrypted = std::fs::read(&path).unwrap();
        assert!(!encrypted
            .windows(sample.len())
            .any(|window| window == sample.as_bytes()));
        assert_eq!(load(&path).unwrap().as_deref(), Some(sample));
        forget(&path).unwrap();
        assert_eq!(load(&path).unwrap(), None);
    }
}

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use base64::Engine;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::model::{ToolErrorDto, ToolResult};

const KEY_FILE: &str = "secrets.key";
const DATA_FILE: &str = "secrets.json";
const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 12;

static SECRET_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredSecret {
    iv: String,
    data: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct SecretFile {
    #[serde(default)]
    secrets: BTreeMap<String, StoredSecret>,
}

pub struct SecretStore {
    dir: PathBuf,
    key: [u8; KEY_LEN],
    secrets: BTreeMap<String, StoredSecret>,
}

impl SecretStore {
    pub fn open(dir: &Path) -> ToolResult<Self> {
        fs::create_dir_all(dir)
            .map_err(|error| ToolErrorDto::new("secretStore", error.to_string()))?;
        let key = load_or_create_key(dir)?;
        let secrets = load_secret_file(dir)?;
        Ok(Self {
            dir: dir.to_owned(),
            key,
            secrets,
        })
    }

    pub fn save(&mut self, name: &str, value: &str) -> ToolResult<()> {
        if name.trim().is_empty() {
            return Err(ToolErrorDto::new(
                "secretKeyRequired",
                "Secret key is required",
            ));
        }
        if value.is_empty() {
            self.secrets.remove(name);
            return Ok(());
        }
        let nonce_bytes = random_bytes::<NONCE_LEN>();
        let cipher = Aes256Gcm::new_from_slice(&self.key)
            .map_err(|error| ToolErrorDto::new("secretStore", error.to_string()))?;
        let nonce = Nonce::from_slice(&nonce_bytes);
        let ciphertext = cipher
            .encrypt(
                nonce,
                Payload {
                    msg: value.as_bytes(),
                    aad: name.as_bytes(),
                },
            )
            .map_err(|error| ToolErrorDto::new("secretStore", error.to_string()))?;
        self.secrets.insert(
            name.to_owned(),
            StoredSecret {
                iv: base64::engine::general_purpose::STANDARD.encode(nonce_bytes),
                data: base64::engine::general_purpose::STANDARD.encode(ciphertext),
            },
        );
        Ok(())
    }

    pub fn load(&self, name: &str) -> ToolResult<Option<String>> {
        let Some(stored) = self.secrets.get(name) else {
            return Ok(None);
        };
        let nonce_bytes = base64::engine::general_purpose::STANDARD
            .decode(&stored.iv)
            .map_err(|error| ToolErrorDto::new("secretStore", error.to_string()))?;
        if nonce_bytes.len() != NONCE_LEN {
            return Err(ToolErrorDto::new("secretStore", "Invalid secret nonce"));
        }
        let ciphertext = base64::engine::general_purpose::STANDARD
            .decode(&stored.data)
            .map_err(|error| ToolErrorDto::new("secretStore", error.to_string()))?;
        let cipher = Aes256Gcm::new_from_slice(&self.key)
            .map_err(|error| ToolErrorDto::new("secretStore", error.to_string()))?;
        let plain = cipher
            .decrypt(
                Nonce::from_slice(&nonce_bytes),
                Payload {
                    msg: ciphertext.as_slice(),
                    aad: name.as_bytes(),
                },
            )
            .map_err(|error| ToolErrorDto::new("secretStore", error.to_string()))?;
        Ok(Some(String::from_utf8_lossy(&plain).into_owned()))
    }

    pub fn delete(&mut self, name: &str) -> ToolResult<()> {
        self.secrets.remove(name);
        Ok(())
    }

    pub fn flush(&self) -> ToolResult<()> {
        let file = SecretFile {
            secrets: self.secrets.clone(),
        };
        let path = self.dir.join(DATA_FILE);
        let temp = self.dir.join(format!(".{DATA_FILE}.tmp"));
        let bytes = serde_json::to_vec_pretty(&file)
            .map_err(|error| ToolErrorDto::new("secretStore", error.to_string()))?;
        fs::write(&temp, bytes)
            .map_err(|error| ToolErrorDto::new("secretStore", error.to_string()))?;
        if path.exists() {
            fs::remove_file(&path)
                .map_err(|error| ToolErrorDto::new("secretStore", error.to_string()))?;
        }
        fs::rename(&temp, &path)
            .map_err(|error| ToolErrorDto::new("secretStore", error.to_string()))?;
        Ok(())
    }
}

pub fn save(dir: &Path, name: &str, value: &str) -> ToolResult<()> {
    let _guard = SECRET_LOCK
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    let mut store = SecretStore::open(dir)?;
    store.save(name, value)?;
    store.flush()
}

pub fn load(dir: &Path, name: &str) -> ToolResult<Option<String>> {
    let _guard = SECRET_LOCK
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    SecretStore::open(dir)?.load(name)
}

pub fn delete(dir: &Path, name: &str) -> ToolResult<()> {
    let _guard = SECRET_LOCK
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    let mut store = SecretStore::open(dir)?;
    store.delete(name)?;
    store.flush()
}

fn load_secret_file(dir: &Path) -> ToolResult<BTreeMap<String, StoredSecret>> {
    let path = dir.join(DATA_FILE);
    if !path.exists() {
        return Ok(BTreeMap::new());
    }
    let bytes =
        fs::read(&path).map_err(|error| ToolErrorDto::new("secretStore", error.to_string()))?;
    let file: SecretFile = serde_json::from_slice(&bytes)
        .map_err(|error| ToolErrorDto::new("secretStore", error.to_string()))?;
    Ok(file.secrets)
}

fn load_or_create_key(dir: &Path) -> ToolResult<[u8; KEY_LEN]> {
    let path = dir.join(KEY_FILE);
    if path.exists() {
        let stored =
            fs::read(&path).map_err(|error| ToolErrorDto::new("secretStore", error.to_string()))?;
        let raw = unprotect_key(&stored)?;
        return raw.try_into().map_err(|_| {
            ToolErrorDto::new("secretStore", "Stored secret key has an invalid length")
        });
    }
    let key = random_bytes::<KEY_LEN>();
    let stored = protect_key(&key)?;
    fs::write(&path, stored)
        .map_err(|error| ToolErrorDto::new("secretStore", error.to_string()))?;
    restrict_key_file(&path)?;
    Ok(key)
}

fn random_bytes<const N: usize>() -> [u8; N] {
    let mut output = [0u8; N];
    let mut offset = 0;
    while offset < N {
        let bytes = *Uuid::new_v4().as_bytes();
        let take = (N - offset).min(bytes.len());
        output[offset..offset + take].copy_from_slice(&bytes[..take]);
        offset += take;
    }
    output
}

#[cfg(windows)]
fn protect_key(key: &[u8]) -> ToolResult<Vec<u8>> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData,
    };

    let input = CRYPT_INTEGER_BLOB {
        cbData: key.len() as u32,
        pbData: key.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    let ok = unsafe {
        CryptProtectData(
            &input,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    if ok == 0 {
        return Err(ToolErrorDto::new(
            "secretStore",
            format!("DPAPI protect failed: {}", std::io::Error::last_os_error()),
        ));
    }
    let bytes =
        unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
    unsafe {
        LocalFree(output.pbData as *mut core::ffi::c_void);
    }
    Ok(bytes)
}

#[cfg(windows)]
fn unprotect_key(stored: &[u8]) -> ToolResult<Vec<u8>> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptUnprotectData,
    };

    let input = CRYPT_INTEGER_BLOB {
        cbData: stored.len() as u32,
        pbData: stored.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    let ok = unsafe {
        CryptUnprotectData(
            &input,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    if ok == 0 {
        return Err(ToolErrorDto::new(
            "secretStore",
            format!(
                "DPAPI unprotect failed: {}",
                std::io::Error::last_os_error()
            ),
        ));
    }
    let bytes =
        unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
    unsafe {
        LocalFree(output.pbData as *mut core::ffi::c_void);
    }
    Ok(bytes)
}

#[cfg(not(windows))]
fn protect_key(key: &[u8]) -> ToolResult<Vec<u8>> {
    Ok(key.to_vec())
}

#[cfg(not(windows))]
fn unprotect_key(stored: &[u8]) -> ToolResult<Vec<u8>> {
    Ok(stored.to_vec())
}

#[cfg(unix)]
fn restrict_key_file(path: &Path) -> ToolResult<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
        .map_err(|error| ToolErrorDto::new("secretStore", error.to_string()))
}

#[cfg(not(unix))]
fn restrict_key_file(_path: &Path) -> ToolResult<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stores_and_loads_encrypted_secrets() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut store = SecretStore::open(dir.path()).expect("store");
        store.save("db:one:password", "s3cret").expect("save");
        store.flush().expect("flush");
        assert_eq!(
            store.load("db:one:password").expect("load").as_deref(),
            Some("s3cret")
        );
        let reopened = SecretStore::open(dir.path()).expect("reopen");
        assert_eq!(
            reopened.load("db:one:password").expect("load").as_deref(),
            Some("s3cret")
        );
        let raw = fs::read_to_string(dir.path().join(DATA_FILE)).expect("json");
        assert!(!raw.contains("s3cret"));
        store.delete("db:one:password").expect("delete");
        store.flush().expect("flush");
        assert_eq!(store.load("db:one:password").expect("load"), None);
    }
}

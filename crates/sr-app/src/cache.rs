//! Downloaded attachments kept on disk, encrypted (XChaCha20-Poly1305), so images and stickers
//! don't download again after a restart. The 32-byte key lives in the Keychain (`secrets`);
//! file names are SHA-256 of the attachment key, so they say nothing.

use std::path::PathBuf;

use chacha20poly1305::aead::{Aead, AeadCore, KeyInit, OsRng};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use sha2::{Digest, Sha256};

const NONCE: usize = 24;

pub struct Cache {
    dir: PathBuf,
    cipher: XChaCha20Poly1305,
    /// A throwaway cache (`scratch`): its folder goes with it.
    scratch: bool,
}

impl Drop for Cache {
    fn drop(&mut self) {
        if self.scratch {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

pub fn dir() -> PathBuf {
    crate::backend::store_path().with_file_name("attachments")
}

impl Cache {
    /// `None` when the Keychain can't hold the key: attachments then stay in memory only.
    pub fn open() -> Option<Cache> {
        let key = crate::secrets::cache_key()?;
        let dir = dir();
        std::fs::create_dir_all(&dir).ok()?;
        Some(Cache { dir, cipher: XChaCha20Poly1305::new(Key::from_slice(&key)), scratch: false })
    }

    /// A throwaway cache under a new key, in its own temporary folder: for snapshot scenes
    /// and tests, which have no Keychain and must not touch the real cache.
    pub fn scratch() -> Option<Cache> {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("sr-scratch-cache-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).ok()?;
        Some(Cache { dir, cipher: XChaCha20Poly1305::new(&XChaCha20Poly1305::generate_key(&mut OsRng)), scratch: true })
    }

    /// Whether the cache holds `key` (the file is there; `get` still checks it decrypts).
    pub fn has(&self, key: &str) -> bool {
        self.path(key).exists()
    }

    fn path(&self, key: &str) -> PathBuf {
        self.dir.join(hex::encode(Sha256::digest(key.as_bytes())))
    }

    pub fn get(&self, key: &str) -> Option<Vec<u8>> {
        let data = std::fs::read(self.path(key)).ok()?;
        if data.len() <= NONCE {
            return None;
        }
        let (nonce, ct) = data.split_at(NONCE);
        self.cipher.decrypt(XNonce::from_slice(nonce), ct).ok()
    }

    /// Forget an entry (a disappeared message's attachment).
    pub fn remove(&self, key: &str) {
        let _ = std::fs::remove_file(self.path(key));
    }

    pub fn put(&self, key: &str, bytes: &[u8]) {
        let nonce = XChaCha20Poly1305::generate_nonce(&mut OsRng);
        let Ok(ct) = self.cipher.encrypt(&nonce, bytes) else { return };
        let path = self.path(key);
        let tmp = path.with_extension("tmp");
        let mut out = nonce.to_vec();
        out.extend_from_slice(&ct);
        if std::fs::write(&tmp, out).is_ok() {
            let _ = std::fs::rename(tmp, path);
        }
    }
}

/// Total bytes in the cache folder.
pub fn size() -> u64 {
    std::fs::read_dir(dir()).map(|d| d.flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_stores_no_plaintext() {
        let dir = std::env::temp_dir().join(format!("sr-cache-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cache = Cache { dir: dir.clone(), cipher: XChaCha20Poly1305::new(Key::from_slice(&[7u8; 32])), scratch: false };
        let secret = b"a photo's bytes: not for the disk in the clear".to_vec();
        cache.put("digest-abc", &secret);
        assert_eq!(cache.get("digest-abc").as_deref(), Some(secret.as_slice()));
        assert!(cache.get("other").is_none());
        let on_disk = std::fs::read(cache.path("digest-abc")).unwrap();
        assert!(!on_disk.windows(10).any(|w| w == &secret[..10]), "ciphertext only");
        let wrong = Cache { dir: dir.clone(), cipher: XChaCha20Poly1305::new(Key::from_slice(&[8u8; 32])), scratch: false };
        assert!(wrong.get("digest-abc").is_none(), "another key can't read it");
        let _ = std::fs::remove_dir_all(dir);
    }
}

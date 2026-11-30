//! The app's secrets in one Keychain item, read once a launch: the attachment cache key and,
//! when the person keeps it there, the store passphrase.
//!
//! sr is signed without an Apple team, so the Keychain knows each build only by its code hash
//! and asks again after every update: once per item, and on every read when the person picks
//! "Allow" over "Always Allow". One item, read once and kept in memory, keeps that to one prompt.

use std::sync::Mutex;

use chacha20poly1305::aead::{KeyInit, OsRng};
use chacha20poly1305::XChaCha20Poly1305;
use rune::credentials::Credentials;

const SERVICE: &str = "dev.signal-rune.sr.secrets";
/// Up to 0.1.4, one item each: moved into `SERVICE` once, then removed.
const OLD_CACHE_KEY: &str = "dev.signal-rune.sr.cache-key";
const OLD_PASSPHRASE: &str = "dev.signal-rune.sr.store-passphrase";
const VERSION: u8 = 1;

struct Secrets {
    cache_key: [u8; 32],
    /// Whether the Keychain holds the passphrase.
    saved: bool,
    /// The saved passphrase until the store has taken it (`take_passphrase`).
    passphrase: Option<String>,
}

/// `None` until the first use; then `Some(None)` when the Keychain refused (declined, locked),
/// so nothing asks again this launch.
static LOADED: Mutex<Option<Option<Secrets>>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut Option<Secrets>) -> T) -> T {
    let mut guard = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    let loaded = guard.get_or_insert_with(|| load(&Credentials::system()));
    f(loaded)
}

/// The attachment cache key; `None` when the Keychain refused.
pub fn cache_key() -> Option<[u8; 32]> {
    with(|s| s.as_ref().map(|s| s.cache_key))
}

/// Whether the Keychain holds the store passphrase.
pub fn passphrase_saved() -> bool {
    with(|s| s.as_ref().is_some_and(|s| s.saved))
}

/// The saved store passphrase, handed over once (it isn't kept in memory after).
pub fn take_passphrase() -> Option<String> {
    with(|s| s.as_mut().and_then(|s| s.passphrase.take()))
}

/// Keep the passphrase in the Keychain, or with `None` remove it.
pub fn set_passphrase(passphrase: Option<&str>) -> Result<(), String> {
    with(|s| {
        let s = s.as_mut().ok_or_else(|| tr!("钥匙串不可用", "The Keychain isn't available").to_string())?;
        let store = Credentials::system();
        store.write(SERVICE, "sr", &encode(&s.cache_key, passphrase)).map_err(|e| e.to_string())?;
        s.saved = passphrase.is_some();
        s.passphrase = None;
        if passphrase.is_none() {
            // A copy from before 0.1.5 that the move couldn't remove.
            let _ = store.delete(OLD_PASSPHRASE);
        }
        Ok(())
    })
}

fn load(store: &Credentials) -> Option<Secrets> {
    match store.read(SERVICE) {
        Ok(Some(c)) => {
            if let Some(s) = decode(c.secret()) {
                return Some(s);
            }
            crate::prefs::diag("secrets: unreadable item, moving the old ones again");
        }
        Ok(None) => {}
        Err(e) => {
            crate::prefs::diag(&format!("secrets: keychain read refused: {e}"));
            return None;
        }
    }
    // None yet: move the old items over (once, after updating from 0.1.4), or start afresh.
    let mut complete = true;
    let cache_key = match store.read(OLD_CACHE_KEY) {
        Ok(Some(c)) if c.secret().len() == 32 => c.secret().try_into().ok(),
        Ok(_) => Some(XChaCha20Poly1305::generate_key(&mut OsRng).into()),
        Err(e) => {
            crate::prefs::diag(&format!("secrets: old cache key refused: {e}"));
            None
        }
    }?;
    let passphrase = match store.read(OLD_PASSPHRASE) {
        Ok(c) => c.and_then(|c| String::from_utf8(c.secret().to_vec()).ok()),
        Err(e) => {
            // Use the key this launch, but don't write an item without the passphrase: the
            // next launch tries again.
            crate::prefs::diag(&format!("secrets: old passphrase refused: {e}"));
            complete = false;
            None
        }
    };
    if complete {
        match store.write(SERVICE, "sr", &encode(&cache_key, passphrase.as_deref())) {
            Ok(()) => {
                let _ = store.delete(OLD_CACHE_KEY);
                let _ = store.delete(OLD_PASSPHRASE);
            }
            Err(e) => crate::prefs::diag(&format!("secrets: keychain write failed: {e}")),
        }
    }
    Some(Secrets { cache_key, saved: passphrase.is_some(), passphrase })
}

/// Version, whether a passphrase follows, the 32-byte key, the passphrase.
fn encode(cache_key: &[u8; 32], passphrase: Option<&str>) -> Vec<u8> {
    let mut out = vec![VERSION, u8::from(passphrase.is_some())];
    out.extend_from_slice(cache_key);
    out.extend_from_slice(passphrase.unwrap_or("").as_bytes());
    out
}

fn decode(bytes: &[u8]) -> Option<Secrets> {
    let (&[VERSION, has], rest) = bytes.split_first_chunk::<2>()? else { return None };
    let (key, pass) = rest.split_first_chunk::<32>()?;
    let passphrase = match has {
        0 if pass.is_empty() => None,
        1 => Some(String::from_utf8(pass.to_vec()).ok()?),
        _ => return None,
    };
    Some(Secrets { cache_key: *key, saved: passphrase.is_some(), passphrase })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_and_decodes() {
        let key = [7u8; 32];
        let s = decode(&encode(&key, Some("pass word"))).unwrap();
        assert_eq!((s.cache_key, s.saved, s.passphrase.as_deref()), (key, true, Some("pass word")));
        let s = decode(&encode(&key, Some(""))).unwrap();
        assert_eq!((s.saved, s.passphrase.as_deref()), (true, Some("")));
        let s = decode(&encode(&key, None)).unwrap();
        assert_eq!((s.saved, s.passphrase), (false, None));
        assert!(decode(&[VERSION, 0]).is_none() && decode(&[9, 0, 1, 2]).is_none());
    }

    #[test]
    fn moves_the_old_items_once() {
        let store = Credentials::memory();
        store.write(OLD_CACHE_KEY, "sr", &[3u8; 32]).unwrap();
        store.write(OLD_PASSPHRASE, "sr", b"secret").unwrap();
        let s = load(&store).unwrap();
        assert_eq!((s.cache_key, s.passphrase.as_deref()), ([3u8; 32], Some("secret")));
        assert!(store.read(OLD_CACHE_KEY).unwrap().is_none() && store.read(OLD_PASSPHRASE).unwrap().is_none(), "old items removed");
        let again = load(&store).unwrap();
        assert_eq!((again.cache_key, again.passphrase.as_deref()), ([3u8; 32], Some("secret")), "read back from the one item");
    }

    #[test]
    fn starts_afresh() {
        let store = Credentials::memory();
        let s = load(&store).unwrap();
        assert!(!s.saved && s.passphrase.is_none());
        assert_eq!(load(&store).unwrap().cache_key, s.cache_key, "the new key is kept");
    }
}

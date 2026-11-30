//! The app's secrets in one Keychain item, read once a launch: the attachment cache key and,
//! when the person keeps it there, the store passphrase.
//!
//! sr is signed without an Apple team, so the Keychain knows each build only by its code hash
//! and asks again after every update: once per item, and on every read when the person picks
//! "Allow" over "Always Allow". One item, read once and kept in memory, keeps that to one prompt.
//!
//! And an update needn't ask at all: the build that is leaving (which the Keychain lets read)
//! hands the secrets to the build that is coming, which keeps them in an item of its own
//! (`hand_over`, `adopt`). Each such item has a new name; a small file beside the store says
//! which one holds the secrets now.

use std::io::{BufRead, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chacha20poly1305::aead::{KeyInit, OsRng};
use chacha20poly1305::XChaCha20Poly1305;
use rune::credentials::Credentials;

/// The item's name until the first handover, and what every later name starts with.
const SERVICE: &str = "dev.signal-rune.sr.secrets";
/// What the program is started with to give the secrets on, and to take them: the names are
/// looked for in a program's bytes before it is started with one (`knows`).
pub const HAND_OVER: &str = "--hand-over-secrets";
pub const ADOPT: &str = "--adopt-secrets";
/// Up to 0.1.4, one item each: moved into `SERVICE` once, then removed.
const OLD_CACHE_KEY: &str = "dev.signal-rune.sr.cache-key";
const OLD_PASSPHRASE: &str = "dev.signal-rune.sr.store-passphrase";
const VERSION: u8 = 1;

struct Secrets {
    /// The Keychain item they are in.
    item: String,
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
    let loaded = guard.get_or_insert_with(|| load(&Credentials::system(), &pointer()));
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
        store.write(&s.item, "sr", &encode(&s.cache_key, passphrase)).map_err(|e| e.to_string())?;
        s.saved = passphrase.is_some();
        s.passphrase = None;
        if passphrase.is_none() {
            // A copy from before 0.1.5 that the move couldn't remove.
            let _ = store.delete(OLD_PASSPHRASE);
        }
        Ok(())
    })
}

/// The file that names the item holding the secrets (there is none before the first handover).
fn pointer() -> PathBuf {
    #[cfg(debug_assertions)]
    if let Some(dir) = std::env::var_os("SR_SECRETS_TEST") {
        // A debug build trying the handover: its own file, and items the real ones aren't.
        return PathBuf::from(dir).join("secrets-item");
    }
    crate::backend::store_path().with_file_name("secrets-item")
}

/// The first item's name: the real one, or a debug build's when it tries the handover.
fn first_item() -> String {
    #[cfg(debug_assertions)]
    if std::env::var_os("SR_SECRETS_TEST").is_some() {
        return format!("{SERVICE}-test");
    }
    SERVICE.to_string()
}

/// A name `adopt` gives an item: the first item's name, a dot, sixteen hex digits.
fn names_an_item(name: &str) -> bool {
    name.strip_prefix(first_item().as_str()).and_then(|rest| rest.strip_prefix('.')).is_some_and(|id| id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// The item the file names, when it names one.
fn pointed(pointer: &Path) -> Option<String> {
    let name = std::fs::read_to_string(pointer).ok()?;
    let name = name.trim();
    names_an_item(name).then(|| name.to_string())
}

fn load(store: &Credentials, pointer: &Path) -> Option<Secrets> {
    // The item a handover left, else the first one.
    let first = first_item();
    for item in pointed(pointer).into_iter().chain([first.clone()]) {
        match store.read(&item) {
            Ok(Some(c)) => {
                if let Some(s) = decode(c.secret(), &item) {
                    return Some(s);
                }
                crate::prefs::diag("secrets: unreadable item");
            }
            Ok(None) => {}
            Err(e) => {
                crate::prefs::diag(&format!("secrets: keychain read refused: {e}"));
                return None;
            }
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
        match store.write(&first, "sr", &encode(&cache_key, passphrase.as_deref())) {
            Ok(()) => {
                let _ = store.delete(OLD_CACHE_KEY);
                let _ = store.delete(OLD_PASSPHRASE);
                // It named an item that is gone: the first one holds them again.
                let _ = std::fs::remove_file(pointer);
            }
            Err(e) => crate::prefs::diag(&format!("secrets: keychain write failed: {e}")),
        }
    }
    Some(Secrets { item: first, cache_key, saved: passphrase.is_some(), passphrase })
}

/// Version, whether a passphrase follows, the 32-byte key, the passphrase.
fn encode(cache_key: &[u8; 32], passphrase: Option<&str>) -> Vec<u8> {
    let mut out = vec![VERSION, u8::from(passphrase.is_some())];
    out.extend_from_slice(cache_key);
    out.extend_from_slice(passphrase.unwrap_or("").as_bytes());
    out
}

fn decode(bytes: &[u8], item: &str) -> Option<Secrets> {
    let (&[VERSION, has], rest) = bytes.split_first_chunk::<2>()? else { return None };
    let (key, pass) = rest.split_first_chunk::<32>()?;
    let passphrase = match has {
        0 if pass.is_empty() => None,
        1 => Some(String::from_utf8(pass.to_vec()).ok()?),
        _ => return None,
    };
    Some(Secrets { item: item.to_string(), cache_key: *key, saved: passphrase.is_some(), passphrase })
}

/// Whether the program at `exe` knows `flag`: one that doesn't would start as the app itself, a
/// second client on the store.
fn knows(exe: &Path, flag: &str) -> bool {
    std::fs::read(exe).is_ok_and(|bytes| bytes.windows(flag.len()).any(|w| w == flag.as_bytes()))
}

/// Zeroes over a copy of the secrets that is done with (as far as the compiler leaves them).
fn wipe(bytes: &mut [u8]) {
    bytes.fill(0);
    std::hint::black_box(bytes);
}

const CODESIGN: &str = "/usr/bin/codesign";

/// What a program must be signed as to count as this one: this process's own designated
/// requirement (its identifier and the certificate that signed it).
fn own_requirement() -> Result<String, String> {
    let out = std::process::Command::new(CODESIGN).args(["-d", "-r-"]).arg(std::process::id().to_string()).output().map_err(|e| e.to_string())?;
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    // An ad hoc build's is commented out ("# designated => cdhash ..."): it names that one
    // build, so no other can be its like.
    let requirement = text.lines().find_map(|l| l.strip_prefix("designated => ")).ok_or("this build isn't signed with a certificate")?;
    if !requirement.contains("certificate") {
        return Err("this build isn't signed with a certificate".into());
    }
    Ok(requirement.to_string())
}

/// Whether `code` (a program on disk, or a running process by its number) is signed as
/// `requirement` asks.
fn signed_as(code: &std::ffi::OsStr, requirement: &str) -> bool {
    std::process::Command::new(CODESIGN).arg("--verify").arg(format!("-R={requirement}")).arg(code)
        .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null())
        .status().is_ok_and(|s| s.success())
}

/// Give the secrets to the build at `new_exe`, about to replace this one, so that the Keychain
/// has nothing to ask it: it is started to take them (`adopt`) and keeps them in an item of its
/// own; the item they were in is then removed. On a failure the item they were in stays, and
/// the new build asks once, as before.
///
/// They go only to a program signed as this one is (same identifier, same certificate), checked
/// on disk and again as the running process, which is started with a clean environment. That
/// keeps out a program that merely asks. It doesn't keep out one written against sr that runs
/// as the same person and plays tricks with processes: nor does the Keychain itself, for a
/// program that can be started with code loaded into it.
pub fn hand_over(new_exe: &Path) -> Result<(), String> {
    hand_over_with(new_exe, &Credentials::system(), &pointer())
}

fn hand_over_with(new_exe: &Path, store: &Credentials, pointer: &Path) -> Result<(), String> {
    use std::process::Stdio;
    if !knows(new_exe, ADOPT) {
        return Err("the new build can't take them".into());
    }
    let requirement = own_requirement()?;
    if !signed_as(new_exe.as_os_str(), &requirement) {
        return Err("the new build isn't signed as this one".into());
    }
    let item = pointed(pointer).unwrap_or_else(first_item);
    let secret = match store.read(&item) {
        Ok(Some(c)) => c.secret().to_vec(),
        Ok(None) => return Err("no secrets to hand over".into()),
        Err(e) => return Err(format!("keychain read refused: {e}")),
    };
    if decode(&secret, &item).is_none() {
        return Err("unreadable item".into());
    }
    // Nothing of this process's environment but what a program needs to find the person's
    // files and Keychain: nothing that loads code into it.
    let mut cmd = std::process::Command::new(new_exe);
    cmd.arg(ADOPT).env_clear().stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let kept = ["HOME", "USER", "LOGNAME", "TMPDIR", "__CF_USER_TEXT_ENCODING"];
    for var in kept.into_iter().chain(cfg!(debug_assertions).then_some("SR_SECRETS_TEST")) {
        if let Some(v) = std::env::var_os(var) {
            cmd.env(var, v);
        }
    }
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let mut secret = secret;
    let result = (|| {
        if !signed_as(std::ffi::OsStr::new(&child.id().to_string()), &requirement) {
            return Err("the started program isn't signed as this one".to_string());
        }
        let mut line = hex::encode(&secret).into_bytes();
        line.push(b'\n');
        let sent = child.stdin.take().ok_or("no pipe")?.write_all(&line);
        wipe(&mut line);
        sent.map_err(|e| e.to_string())?;
        // It answers within moments; a program that doesn't is stopped below.
        let out = child.stdout.take().ok_or("no pipe")?;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut answer = String::new();
            let _ = std::io::BufReader::new(out).read_line(&mut answer);
            let _ = tx.send(answer);
        });
        match rx.recv_timeout(std::time::Duration::from_secs(20)) {
            Ok(answer) if answer.trim() == "adopted" => Ok(()),
            Ok(_) => Err("the new build didn't take them".to_string()),
            Err(_) => Err("the new build didn't answer".to_string()),
        }
    })();
    wipe(&mut secret);
    if result.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
    result?;
    // The new build's item holds them now (and the file names it): the old one goes.
    if pointed(pointer).is_some_and(|now| now != item) {
        let _ = store.delete(&item);
    }
    Ok(())
}

/// Take the secrets the leaving build writes to this process's input (`hand_over`): into a new
/// Keychain item, which is this build's own, so the Keychain lets it read without asking.
///
/// Only from a build signed as this one: what any other program pipes in is refused (it would
/// replace the secrets, with nothing asked).
pub fn adopt() -> Result<(), String> {
    let requirement = own_requirement()?;
    if !signed_as(std::ffi::OsStr::new(&std::os::unix::process::parent_id().to_string()), &requirement) {
        return Err("not asked by a build signed as this one".into());
    }
    adopt_from(std::io::stdin().lock(), &Credentials::system(), &pointer())
}

/// A debug build, trying the handover: test secrets to start from, among the test items.
#[cfg(debug_assertions)]
pub fn seed() -> Result<(), String> {
    if std::env::var_os("SR_SECRETS_TEST").is_none() {
        return Err("only among the test items (SR_SECRETS_TEST)".into());
    }
    adopt_from(std::io::stdin().lock(), &Credentials::system(), &pointer())
}

fn adopt_from(input: impl BufRead, store: &Credentials, pointer: &Path) -> Result<(), String> {
    let mut line = Vec::new();
    // A key and a passphrase: far under this.
    input.take(64 * 1024).read_until(b'\n', &mut line).map_err(|e| e.to_string())?;
    let sent = hex::decode(line.trim_ascii());
    wipe(&mut line);
    let mut secret = sent.map_err(|_| "not what a handover sends")?;
    if decode(&secret, "").is_none() {
        return Err("not what a handover sends".into());
    }
    // A name nothing could have prepared an item under.
    let item = format!("{}.{:016x}", first_item(), rand::random::<u64>());
    let written = store.write(&item, "sr", &secret);
    let kept = written.is_ok() && matches!(store.read(&item), Ok(Some(c)) if c.secret() == secret.as_slice());
    wipe(&mut secret);
    written.map_err(|e| e.to_string())?;
    // The file names it only once it is there to read; written whole or not at all.
    let named = kept && {
        let tmp = pointer.with_extension("new");
        pointer.parent().is_some_and(|dir| std::fs::create_dir_all(dir).is_ok())
            && std::fs::write(&tmp, format!("{item}\n")).is_ok()
            && std::fs::rename(&tmp, pointer).is_ok()
    };
    if !named {
        let _ = store.delete(&item);
        return Err(if kept { "couldn't note the new item" } else { "the Keychain didn't keep them" }.into());
    }
    Ok(())
}

/// A debug build, trying the handover: whether this build reads the secrets (without a word of
/// what they are).
#[cfg(debug_assertions)]
pub fn check() -> Result<String, String> {
    let (store, pointer) = (Credentials::system(), pointer());
    let item = pointed(&pointer).unwrap_or_else(first_item);
    match store.read(&item) {
        Ok(Some(c)) if decode(c.secret(), &item).is_some() => Ok(format!(
            "readable by build {}, in an item {}",
            // What scripts/handover-check.sh tells its two builds apart by.
            option_env!("SR_BUILD_TAG").unwrap_or("?"),
            if item == first_item() { "with the first name" } else { "a handover made" }
        )),
        Ok(Some(_)) => Err("unreadable item".into()),
        Ok(None) => Err("no item".into()),
        Err(e) => Err(format!("refused: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_and_decodes() {
        let key = [7u8; 32];
        let decode = |bytes: &[u8]| decode(bytes, SERVICE);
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
        let nowhere = std::path::PathBuf::from("/nonexistent/secrets-item");
        let load = |store: &Credentials| load(store, &nowhere);
        let s = load(&store).unwrap();
        assert_eq!((s.cache_key, s.passphrase.as_deref()), ([3u8; 32], Some("secret")));
        assert!(store.read(OLD_CACHE_KEY).unwrap().is_none() && store.read(OLD_PASSPHRASE).unwrap().is_none(), "old items removed");
        let again = load(&store).unwrap();
        assert_eq!((again.cache_key, again.passphrase.as_deref()), ([3u8; 32], Some("secret")), "read back from the one item");
    }

    /// A folder of its own for the file that names the item.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sr-secrets-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("secrets-item")
    }

    fn sent(key: &[u8; 32], passphrase: Option<&str>) -> std::io::Cursor<Vec<u8>> {
        std::io::Cursor::new(format!("{}\n", hex::encode(encode(key, passphrase))).into_bytes())
    }

    #[test]
    fn a_handover_is_taken_into_an_item_of_its_own() {
        let store = Credentials::memory();
        let file = scratch("taken");
        store.write(SERVICE, "sr", &encode(&[1u8; 32], Some("old"))).unwrap();
        adopt_from(sent(&[5u8; 32], Some("pass")), &store, &file).unwrap();
        let item = pointed(&file).expect("the file names the new item");
        assert!(names_an_item(&item) && item != SERVICE);
        // The next launch reads the new item, and writes to it.
        let s = load(&store, &file).unwrap();
        assert_eq!((s.item.as_str(), s.cache_key, s.passphrase.as_deref()), (item.as_str(), [5u8; 32], Some("pass")));
        // Each handover has a name of its own.
        adopt_from(sent(&[6u8; 32], None), &store, &file).unwrap();
        assert_ne!(pointed(&file).unwrap(), item);
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn what_a_handover_does_not_send_is_refused() {
        let store = Credentials::memory();
        let file = scratch("refused");
        for bad in ["", "not hex\n", "0102\n", "ff00\n"] {
            assert!(adopt_from(std::io::Cursor::new(bad.as_bytes().to_vec()), &store, &file).is_err(), "{bad:?}");
        }
        assert!(!file.exists(), "nothing is named");
    }

    #[test]
    fn the_file_names_only_items_a_handover_made() {
        let store = Credentials::memory();
        let file = scratch("names");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        store.write(SERVICE, "sr", &encode(&[1u8; 32], Some("first"))).unwrap();
        store.write("someone.elses.item", "sr", &encode(&[9u8; 32], Some("theirs"))).unwrap();
        // Another item's name, a name of the wrong shape, an item that is gone: the first item.
        for named in ["someone.elses.item", "dev.signal-rune.sr.secrets.xyz", "dev.signal-rune.sr.secrets.0123456789abcdef", SERVICE] {
            std::fs::write(&file, named).unwrap();
            let s = load(&store, &file).unwrap();
            assert_eq!((s.item.as_str(), s.passphrase.as_deref()), (SERVICE, Some("first")), "{named}");
        }
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn a_program_is_asked_only_what_it_knows() {
        let file = scratch("knows");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, b"\0\0--adopt-secrets\0").unwrap();
        assert!(knows(&file, ADOPT) && !knows(&file, HAND_OVER));
        assert!(!knows(&file.with_file_name("missing"), ADOPT));
        // Handing over to a program that doesn't know how is refused before it is started.
        std::fs::write(&file, b"an older build").unwrap();
        assert!(hand_over_with(&file, &Credentials::memory(), &file.with_file_name("none")).is_err());
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn starts_afresh() {
        let store = Credentials::memory();
        let nowhere = std::path::PathBuf::from("/nonexistent/secrets-item");
        let load = |store: &Credentials| load(store, &nowhere);
        let s = load(&store).unwrap();
        assert!(!s.saved && s.passphrase.is_none());
        assert_eq!(load(&store).unwrap().cache_key, s.cache_key, "the new key is kept");
    }
}

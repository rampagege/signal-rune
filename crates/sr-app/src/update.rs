//! Updates from the project's GitHub releases: check the latest, download the zipped app and
//! its signature, check the signature against the key built in here (so a release that didn't
//! come from the release script is refused, whoever uploaded it), check the bundle, then swap
//! it in for the running app and start it.
//!
//! Requests go to GitHub only and carry nothing about the user (a generic user agent, no
//! account, no device details).

use std::path::{Path, PathBuf};

use anyhow::Context as _;

/// Where releases are published.
pub const REPO: &str = "rampagege/signal-rune";
/// The release script's public key (XEd25519, as libsignal serializes it, in base64).
pub const PUBLIC_KEY: &str = "Bb05Wza9t1oislD7noZrDmeVNihlyvw6bF6LFiq6Wx0l";
const BUNDLE_ID: &str = "dev.signal-rune.sr";
const AGENT: &str = "sr-updater";

/// A published version.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub notes: String,
    zip: String,
    sig: String,
}

/// The running version.
pub fn current() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Whether version `a` is newer than `b` (dotted numbers; anything after `-` is ignored).
pub fn newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| -> Vec<u64> { v.trim_start_matches('v').split('-').next().unwrap_or_default().split('.').map(|p| p.parse().unwrap_or(0)).collect() };
    let (a, b) = (parts(a), parts(b));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

fn client() -> anyhow::Result<reqwest::Client> {
    Ok(reqwest::Client::builder().user_agent(AGENT).timeout(std::time::Duration::from_secs(600)).build()?)
}

/// The latest release, if it's newer than this one.
pub async fn check() -> anyhow::Result<Option<Release>> {
    Ok(latest().await?.filter(|r| newer(&r.version, current())))
}

/// The latest release, whatever its version.
pub async fn latest() -> anyhow::Result<Option<Release>> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let response = client()?.get(url).header("Accept", "application/vnd.github+json").send().await?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let json: serde_json::Value = response.error_for_status()?.json().await?;
    let version = json["tag_name"].as_str().context(tr!("发布没有版本号", "The release has no version"))?.trim_start_matches('v').to_string();
    let asset = |suffix: &str| {
        json["assets"].as_array().and_then(|list| list.iter().find(|a| a["name"].as_str().is_some_and(|n| n.ends_with(suffix)))).and_then(|a| a["browser_download_url"].as_str()).map(str::to_string)
    };
    Ok(Some(Release {
        version,
        notes: json["body"].as_str().unwrap_or_default().trim().to_string(),
        zip: asset(".zip").context(tr!("发布里没有安装包", "The release has no app"))?,
        sig: asset(".zip.sig").context(tr!("发布里没有签名", "The release has no signature"))?,
    }))
}

/// Our own folder for downloads (and the version replaced, kept until the next update).
pub fn dir() -> PathBuf {
    directories::BaseDirs::new().map_or_else(std::env::temp_dir, |d| d.cache_dir().to_path_buf()).join("sr-update")
}

/// Whether `signature` (base64) signs `bytes` with the release key.
pub fn verify(bytes: &[u8], signature: &str) -> bool {
    use base64::Engine as _;
    use presage::libsignal_service::protocol::PublicKey;
    let b64 = base64::engine::general_purpose::STANDARD;
    let (Ok(key), Ok(sig)) = (b64.decode(PUBLIC_KEY), b64.decode(signature.trim())) else { return false };
    PublicKey::deserialize(&key).is_ok_and(|k| k.verify_signature(bytes, &sig))
}

fn plist_value(app: &Path, key: &str) -> Option<String> {
    let out = std::process::Command::new("/usr/bin/plutil").args(["-extract", key, "raw", "-o", "-"]).arg(app.join("Contents/Info.plist")).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Download, check and unpack a release; returns the new app, ready to swap in.
pub async fn download(release: &Release) -> anyhow::Result<PathBuf> {
    let client = client()?;
    let zip = client.get(&release.zip).send().await?.error_for_status()?.bytes().await?;
    let sig = client.get(&release.sig).send().await?.error_for_status()?.text().await?;
    anyhow::ensure!(verify(&zip, &sig), "{}", trf!("安装包签名不对，已丢弃", "The update's signature is wrong; discarded"));
    let root = dir().join(format!("sr-{}", release.version));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root)?;
    let zip_path = root.join("sr.zip");
    std::fs::write(&zip_path, &zip)?;
    let unpacked = std::process::Command::new("/usr/bin/ditto").args(["-x", "-k"]).arg(&zip_path).arg(&root).status()?;
    anyhow::ensure!(unpacked.success(), "{}", trf!("解压安装包失败", "Couldn't unpack the update"));
    let _ = std::fs::remove_file(&zip_path);
    let app = root.join("sr.app");
    anyhow::ensure!(plist_value(&app, "CFBundleIdentifier").as_deref() == Some(BUNDLE_ID), "{}", trf!("安装包不是 sr", "The update isn't sr"));
    anyhow::ensure!(plist_value(&app, "CFBundleShortVersionString").as_deref() == Some(release.version.as_str()), "{}", trf!("安装包版本不对", "The update's version doesn't match"));
    let signed = std::process::Command::new("/usr/bin/codesign").args(["--verify", "--deep", "--strict"]).arg(&app).status()?;
    anyhow::ensure!(signed.success(), "{}", trf!("安装包的代码签名无效", "The update's code signature is invalid"));
    Ok(app)
}

/// The running app's bundle, when it runs from one (a dev build doesn't update itself).
pub fn running_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let app = exe.parent()?.parent()?.parent()?;
    (app.extension().is_some_and(|e| e == "app") && app.join("Contents/Info.plist").exists()).then(|| app.to_path_buf())
}

/// Swap `new_app` in for the running one once this process has quit, then start it. The
/// replaced version goes to `previous/` (kept until the next update). The caller quits next.
pub fn install_after_quit(new_app: &Path) -> anyhow::Result<()> {
    let current = running_bundle().context(tr!("不是从 sr.app 运行的，无法自动替换", "Not running from sr.app, so it can't replace itself"))?;
    let previous = dir().join("previous");
    std::fs::create_dir_all(&previous)?;
    let script = dir().join("install.sh");
    let quote = |p: &Path| format!("'{}'", p.display().to_string().replace('\'', "'\\''"));
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\n\
             # Written by sr: replace the app once it has quit, then start the new one.\n\
             while kill -0 {pid} 2>/dev/null; do sleep 0.2; done\n\
             rm -rf {prev}/sr.app\n\
             mv {cur} {prev}/sr.app || exit 1\n\
             if ! mv {new} {cur}; then mv {prev}/sr.app {cur}; open {cur}; exit 1; fi\n\
             open {cur}\n",
            pid = std::process::id(),
            prev = quote(&previous),
            cur = quote(&current),
            new = quote(new_app),
        ),
    )?;
    std::process::Command::new("/bin/sh").arg(&script).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn()?;
    Ok(())
}

/// Release tooling (the release script calls these): a new signing key, or a signature.
pub mod release {
    use base64::Engine as _;
    use presage::libsignal_service::protocol::{KeyPair, PrivateKey};

    fn key_file() -> std::path::PathBuf {
        directories::BaseDirs::new().map(|d| d.home_dir().join(".config/sr-release/update.key")).unwrap_or_default()
    }

    /// Make the release key (once): the private half stays in ~/.config/sr-release, readable
    /// only by this user; prints the public half to build in.
    pub fn keygen() -> anyhow::Result<()> {
        let path = key_file();
        anyhow::ensure!(!path.exists(), "{} already exists", path.display());
        let pair = KeyPair::generate(&mut rand::rng());
        std::fs::create_dir_all(path.parent().unwrap_or(&path))?;
        std::fs::write(&path, pair.private_key.serialize())?;
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        println!("{}", base64::engine::general_purpose::STANDARD.encode(pair.public_key.serialize()));
        Ok(())
    }

    /// Write `<file>.sig` next to `file`.
    pub fn sign(file: &std::path::Path) -> anyhow::Result<()> {
        let key = PrivateKey::deserialize(&std::fs::read(key_file())?).map_err(|e| anyhow::anyhow!("{e}"))?;
        let bytes = std::fs::read(file)?;
        let sig = key.calculate_signature(&bytes, &mut rand::rng()).map_err(|e| anyhow::anyhow!("{e}"))?;
        anyhow::ensure!(super::verify_with(&bytes, &sig, &key), "signature doesn't verify with the built-in key");
        let out = std::path::PathBuf::from(format!("{}.sig", file.display()));
        std::fs::write(&out, base64::engine::general_purpose::STANDARD.encode(sig))?;
        println!("{}", out.display());
        Ok(())
    }
}

/// The release script refuses to sign with a key the app wouldn't accept.
fn verify_with(bytes: &[u8], sig: &[u8], key: &presage::libsignal_service::protocol::PrivateKey) -> bool {
    use base64::Engine as _;
    let public = key.public_key().map(|p| base64::engine::general_purpose::STANDARD.encode(p.serialize())).unwrap_or_default();
    public == PUBLIC_KEY && verify(bytes, &base64::engine::general_purpose::STANDARD.encode(sig))
}

/// The release notes in the interface's language. Notes are written as a Chinese paragraph
/// and an English one, a blank line between: the Chinese paragraphs for a Chinese interface,
/// the others for an English one. Notes in one language only show whole.
pub fn notes_for(notes: &str, english: bool) -> String {
    let notes = notes.replace("\r\n", "\n");
    // Chinese by weight, not by a single character: English notes may quote a Chinese label,
    // and Chinese ones name commands and files.
    let chinese = |p: &str| {
        let han = p.chars().filter(|c| ('\u{4e00}'..='\u{9fff}').contains(c)).count();
        han > 0 && han * 4 >= p.chars().filter(char::is_ascii_alphabetic).count()
    };
    let paragraphs: Vec<&str> = notes.split("\n\n").map(str::trim).filter(|p| !p.is_empty()).collect();
    let mine: Vec<&str> = paragraphs.iter().copied().filter(|p| chinese(p) != english).collect();
    if mine.is_empty() { paragraphs.join("\n\n") } else { mine.join("\n\n") }
}

#[cfg(test)]
mod tests {
    use super::{newer, notes_for};

    #[test]
    fn notes_show_in_the_interface_language() {
        let both = "- 修复：崩溃。\n- 新图标。\r\n\r\n- Fixed: a crash.\n- New icon.";
        assert_eq!(notes_for(both, false), "- 修复：崩溃。\n- 新图标。");
        assert_eq!(notes_for(both, true), "- Fixed: a crash.\n- New icon.");
        // One language only: shown as it is, whatever the interface's.
        assert_eq!(notes_for("- Fixed: a crash.", false), "- Fixed: a crash.");
        assert_eq!(notes_for("- 修复：崩溃。", true), "- 修复：崩溃。");
        // Each paragraph by what it mostly is: English may quote a Chinese label, Chinese a file.
        let quoting = "- 发布前运行 scripts/mem-check.sh 实测内存。\n\n- Click “始终允许” (Always Allow) when the Keychain asks.";
        assert_eq!(notes_for(quoting, false), "- 发布前运行 scripts/mem-check.sh 实测内存。");
        assert_eq!(notes_for(quoting, true), "- Click “始终允许” (Always Allow) when the Keychain asks.");
    }

    /// The notes in the repo read right in both languages: the same number of items each
    /// (from 0.1.2 on; before that they were Chinese only).
    #[test]
    fn every_release_has_its_notes_in_both_languages() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/releases");
        let mut seen = 0;
        for entry in std::fs::read_dir(dir).expect("docs/releases").flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let notes = std::fs::read_to_string(entry.path()).expect("notes");
            let (zh, en) = (notes_for(&notes, false), notes_for(&notes, true));
            seen += 1;
            if matches!(name.as_str(), "0.1.0.md" | "0.1.1.md") {
                continue;
            }
            assert_ne!(zh, en, "{name}: one language only, or no blank line between the two");
            assert_eq!(zh.lines().count(), en.lines().count(), "{name}: an item is missing in one language");
            assert!(!en.chars().any(|c| ('\u{3000}'..='\u{303f}').contains(&c) || c == '，' || c == '：'), "{name}: Chinese punctuation in the English notes");
        }
        assert!(seen >= 7);
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(newer("0.1.10", "0.1.9"));
        assert!(newer("v1.0.0", "0.9.9"));
        assert!(newer("0.2", "0.1.5"));
        assert!(!newer("0.1.0", "0.1.0"));
        assert!(!newer("0.1.0", "0.1.1"));
        assert!(!newer("0.1.0-beta", "0.1.0"));
    }

    #[test]
    fn a_stranger_signature_is_refused() {
        assert!(!super::verify(b"anything", "AAAA"));
    }
}

//! What sr holds in memory, by kind, for the diagnostics log and the tests that keep it bounded.
//! Counts and sizes only: nothing of what the messages or pictures say.

/// Decoded pictures and downloaded bytes held by the UI, as (how many, bytes).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Memory {
    /// Decoded pictures: message rows', the media grid's, the picker's.
    pub pictures: (usize, usize),
    /// Attachment bytes in memory (the disk cache keeps the rest).
    pub bytes: (usize, usize),
    /// Decoded faces.
    pub faces: (usize, usize),
    /// The sticker picker's stickers, as they came (not decoded).
    pub stickers: (usize, usize),
    /// Videos' first frames.
    pub video_frames: usize,
    /// GIFs looping in rows.
    pub gifs: usize,
    /// Messages of the open chat.
    pub messages: usize,
}

impl Memory {
    /// One line for the log: megabytes to one decimal.
    pub fn line(&self) -> String {
        let mb = |b: usize| format!("{:.1} MB", b as f64 / 1_048_576.0);
        let whole = resident().map_or("?".into(), |b| mb(b as usize));
        format!(
            "mem: resident {whole}; pictures {} / {}; bytes {} / {}; faces {} / {}; stickers {} / {}; video frames {}; gifs {}; messages {}",
            self.pictures.0,
            mb(self.pictures.1),
            self.bytes.0,
            mb(self.bytes.1),
            self.faces.0,
            mb(self.faces.1),
            self.stickers.0,
            mb(self.stickers.1),
            self.video_frames,
            self.gifs,
            self.messages,
        )
    }
}

/// The process's resident memory in bytes, as `ps` reports it (close to, not the same as,
/// Activity Monitor's figure; this crate has no unsafe code to ask the kernel itself).
pub fn resident() -> Option<u64> {
    let out = std::process::Command::new("/bin/ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output().ok()?;
    String::from_utf8(out.stdout).ok()?.trim().parse::<u64>().ok().map(|kb| kb * 1024)
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_resident_memory() {
        assert!(super::resident().expect("ps") > 1_000_000);
    }
}

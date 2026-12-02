//! Video frames to sr, over a Unix socket sr listens on (`--frames <path>`): the newest frame of
//! each kind, never a queue (a slow reader gets fewer frames, the call doesn't wait on it).
//!
//! Each frame: a 16-byte header, little-endian, then its bytes:
//!     kind u8 (0 theirs, 1 our camera) · format u8 (0 BGRA, 1 NV12 full range) · 0u16 ·
//!     width u32 · height u32 · length u32

use std::{
    io::Write,
    os::unix::net::UnixStream,
    sync::{Arc, Condvar, Mutex, OnceLock},
};

pub const THEIRS: u8 = 0;
pub const OURS: u8 = 1;
pub const BGRA: u8 = 0;
pub const NV12: u8 = 1;

pub struct Frame {
    pub kind: u8,
    pub format: u8,
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}

type Slots = Arc<(Mutex<[Option<Frame>; 2]>, Condvar)>;

pub struct Frames {
    slots: Slots,
}

static OUT: OnceLock<Frames> = OnceLock::new();

/// Connect to sr's socket and start writing; frames put before (or without) one are dropped.
pub fn connect(path: &str) -> std::io::Result<()> {
    let mut stream = UnixStream::connect(path)?;
    let slots: Slots = Arc::default();
    let shared = slots.clone();
    std::thread::Builder::new().name("frames".into()).spawn(move || {
        loop {
            let frames: Vec<Frame> = {
                let (lock, ready) = &*shared;
                let mut slots = lock.lock().unwrap();
                while slots.iter().all(Option::is_none) {
                    slots = ready.wait(slots).unwrap();
                }
                slots.iter_mut().filter_map(Option::take).collect()
            };
            for f in frames {
                let mut header = [0u8; 16];
                header[0] = f.kind;
                header[1] = f.format;
                header[4..8].copy_from_slice(&f.w.to_le_bytes());
                header[8..12].copy_from_slice(&f.h.to_le_bytes());
                header[12..16].copy_from_slice(&(f.data.len() as u32).to_le_bytes());
                if stream.write_all(&header).and_then(|()| stream.write_all(&f.data)).is_err() {
                    return;
                }
            }
        }
    })?;
    let _ = OUT.set(Frames { slots });
    Ok(())
}

/// Whether sr takes frames (so there's a point making them).
pub fn wanted() -> bool {
    OUT.get().is_some()
}

/// The newest frame of its kind, replacing one not yet written.
pub fn put(frame: Frame) {
    let Some(out) = OUT.get() else { return };
    let (lock, ready) = &*out.slots;
    let kind = usize::from(frame.kind.min(1));
    lock.lock().unwrap()[kind] = Some(frame);
    ready.notify_one();
}

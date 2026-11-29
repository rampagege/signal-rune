//! Automated fling through the open conversation, recording frame intervals, as the GPUI
//! spike's `bench.rs` does: scroll up `step` points each frame until the oldest message is at
//! the top, then print percentiles, CPU time and RSS, and quit.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use rune::{FrameEncoded, FrameOutcome, Tx};

use crate::State;

thread_local! {
    static RECORDING: Cell<bool> = const { Cell::new(false) };
    static FRAMES: RefCell<Vec<Instant>> = const { RefCell::new(Vec::new()) };
    /// Frame outcomes while recording: drawn, unchanged, skipped; and bench polls.
    static OUTCOMES: Cell<[u32; 4]> = const { Cell::new([0; 4]) };
}

fn count(i: usize) {
    OUTCOMES.with(|o| { let mut v = o.get(); v[i] += 1; o.set(v); });
}

pub struct Run {
    step: f32,
    warmup: u32,
    started: Option<(Instant, Duration)>,
}

impl Run {
    pub fn new(step: f32) -> Run {
        Run { step, warmup: 0, started: None }
    }
}

/// Every drawn frame's encode time while the bench runs.
pub fn record_frame(f: &FrameEncoded) {
    if !RECORDING.with(Cell::get) {
        return;
    }
    match f.outcome() {
        FrameOutcome::Drawn => {
            count(0);
            FRAMES.with(|frames| frames.borrow_mut().push(f.at()));
        }
        FrameOutcome::Unchanged => count(1),
        _ => count(2),
    }
}

/// One bench frame from `poll`. Returns whether state the view reads changed.
pub fn step(s: &mut State, tx: &mut Tx) -> bool {
    if s.bench.is_none() {
        s.just_prepended = false;
        return false;
    }
    let at_top = s.window_start == 0 && !s.loading && s.offset.get() <= 0.5;
    let Some(run) = s.bench.as_mut() else { return false };
    if run.started.is_none() {
        // Wait for the timeline to lay out at its end before timing.
        if s.offset.get() <= 0.0 && run.warmup < 120 {
            run.warmup += 1;
            tx.wake_after(Duration::ZERO);
            return false;
        }
        run.started = Some((Instant::now(), cpu_time()));
        RECORDING.with(|r| r.set(true));
    }
    if at_top {
        RECORDING.with(|r| r.set(false));
        let (started, cpu_start) = run.started.expect("started above");
        report(started, cpu_time().saturating_sub(cpu_start));
        if let Some(kib) = rss_kib() {
            eprintln!("bench: rss after full scroll {} MiB", kib / 1024);
        }
        tx.quit();
        return false;
    }
    count(3);
    if std::mem::take(&mut s.just_prepended) {
        // Let this frame's prepend anchor settle; continue from the new offset next frame.
        tx.wake_after(Duration::ZERO);
        return false;
    }
    let y = s.offset.get();
    tx.scroll_to_y("scroller", (y - run.step).max(0.0));
    tx.wake_after(Duration::ZERO);
    false
}

fn report(started: Instant, cpu: Duration) {
    let stamps = FRAMES.with(|f| f.borrow().clone());
    let mut frames: Vec<f64> = stamps.windows(2).map(|w| (w[1] - w[0]).as_secs_f64() * 1000.0).collect();
    if frames.is_empty() {
        eprintln!("bench: no frames recorded");
        return;
    }
    frames.sort_by(f64::total_cmp);
    let pct = |p: f64| frames[((frames.len() - 1) as f64 * p).round() as usize];
    let slow = frames.iter().filter(|ms| **ms > 25.0).count();
    eprintln!(
        "bench: {} frames in {:.1?}; frame ms p50 {:.1} p95 {:.1} p99 {:.1} max {:.1}; {} frames > 25 ms",
        frames.len(),
        started.elapsed(),
        pct(0.5),
        pct(0.95),
        pct(0.99),
        pct(1.0),
        slow,
    );
    let [drawn, unchanged, skipped, polls] = OUTCOMES.with(Cell::get);
    eprintln!("bench: frames drawn {drawn}, unchanged {unchanged}, skipped {skipped}; bench polls {polls}");
    eprintln!(
        "bench: cpu {:.0} ms total, {:.2} ms per frame",
        cpu.as_secs_f64() * 1000.0,
        cpu.as_secs_f64() * 1000.0 / frames.len() as f64,
    );
}

/// User + system CPU time of this process so far.
fn cpu_time() -> Duration {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::zeroed();
    // SAFETY: getrusage fills the struct; RUSAGE_SELF is always valid.
    let usage = unsafe {
        libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr());
        usage.assume_init()
    };
    let tv = |t: libc::timeval| Duration::new(t.tv_sec as u64, t.tv_usec as u32 * 1000);
    tv(usage.ru_utime) + tv(usage.ru_stime)
}

/// Prints RSS every 10 s.
pub fn spawn_rss_sampler() {
    std::thread::spawn(|| {
        loop {
            std::thread::sleep(Duration::from_secs(10));
            if let Some(kib) = rss_kib() {
                eprintln!("metrics: rss {} MiB", kib / 1024);
            }
        }
    });
}

/// Resident set size via `ps` (same method as the patched GPUI spike on macOS).
pub fn rss_kib() -> Option<u64> {
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

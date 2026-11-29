//! Automated fling through the open conversation, recording frame times.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::{App, Entity, Pixels, Window, px};

use crate::conversation::ConversationView;

type Done = Box<dyn FnOnce(&mut App)>;

struct Run {
    cpu_start: Duration,
    view: Entity<ConversationView>,
    step: Pixels,
    started: Instant,
    last_frame: Instant,
    frames: Vec<Duration>,
    done: Option<Done>,
}

/// Scrolls up by `step` per frame until the oldest message is visible, then
/// prints frame-time percentiles and calls `done`.
pub fn start(
    view: Entity<ConversationView>,
    step: f32,
    window: &mut Window,
    done: impl FnOnce(&mut App) + 'static,
) {
    let now = Instant::now();
    let run = Rc::new(RefCell::new(Run {
        cpu_start: cpu_time(),
        view,
        step: px(step),
        started: now,
        last_frame: now,
        frames: Vec::new(),
        done: Some(Box::new(done)),
    }));
    window.on_next_frame(move |window, cx| frame(run, window, cx));
}

fn frame(run: Rc<RefCell<Run>>, window: &mut Window, cx: &mut App) {
    let (view, step, finished) = {
        let mut state = run.borrow_mut();
        let now = Instant::now();
        let elapsed = now - state.last_frame;
        state.last_frame = now;
        state.frames.push(elapsed);
        let finished = state.view.read(cx).is_at_top();
        // signal-rune bench patch: progress, to diagnose runs that never reach the top.
        if std::env::var_os("BENCH_DEBUG").is_some() && state.frames.len() % 200 == 0 {
            let v = state.view.read(cx);
            eprintln!("debug: frame {} loaded {} at_top {}", state.frames.len(), v.loaded_count(), finished);
        }
        (state.view.clone(), state.step, finished)
    };

    if finished {
        report(&run.borrow());
        let done = run.borrow_mut().done.take();
        if let Some(done) = done {
            done(cx);
        }
        return;
    }
    view.update(cx, |view, cx| view.scroll_by(-step, cx));
    window.on_next_frame(move |window, cx| frame(run, window, cx));
}

fn report(run: &Run) {
    // The first sample spans startup, not a frame.
    let mut frames: Vec<f64> = run.frames[1..]
        .iter()
        .map(|d| d.as_secs_f64() * 1000.0)
        .collect();
    if frames.is_empty() {
        return;
    }
    frames.sort_by(f64::total_cmp);
    let pct = |p: f64| frames[((frames.len() - 1) as f64 * p).round() as usize];
    let slow = frames.iter().filter(|ms| **ms > 25.0).count();
    eprintln!(
        "bench: {} frames in {:.1?}; frame ms p50 {:.1} p95 {:.1} p99 {:.1} max {:.1}; {} frames > 25 ms",
        frames.len(),
        run.started.elapsed(),
        pct(0.5),
        pct(0.95),
        pct(0.99),
        pct(1.0),
        slow,
    );
    // signal-rune bench patch: process CPU time spent during the fling.
    let cpu = cpu_time().saturating_sub(run.cpu_start);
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

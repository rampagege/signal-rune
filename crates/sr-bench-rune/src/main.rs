//! Copiale's chat prototype (`bench/gpui-spike`) on Rune, measured the same way.
//!
//! Same dataset (`bench/fixtures`), window size, row content, paging (200 per page, 30 ms
//! simulated latency, load within 20 rows of the top) and flags:
//! - `--metrics`: print time to first frame, then RSS every 10 s.
//! - `--bench-scroll [px]`: scroll from newest to oldest at `px` per frame (default 200),
//!   print frame intervals, CPU time and RSS, then quit.

mod bench;
mod view;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::OnceLock;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use fixtures::Dataset;
use rune::{App, AppSpec, TextEdit, Tx, Waker};

/// Messages loaded per page.
pub const PAGE: usize = 200;
/// Load the previous page when this close to the oldest loaded message.
const LOAD_THRESHOLD: usize = 20;
/// Simulated storage latency for loading older messages.
const LOAD_LATENCY: Duration = Duration::from_millis(30);

static STARTED: OnceLock<Instant> = OnceLock::new();
static ARGS: OnceLock<Args> = OnceLock::new();

#[derive(Default)]
struct Args {
    metrics: bool,
    bench_scroll: Option<f32>,
}

pub struct State {
    pub dataset: Dataset,
    /// Index into `dataset.conversations` (most recent first; 0 is the 4000-message one).
    pub open: usize,
    /// Index in the open conversation's messages of the first loaded message.
    pub window_start: usize,
    pub loading: bool,
    loaded_tx: mpsc::Sender<usize>,
    loaded_rx: mpsc::Receiver<usize>,
    waker: Option<Waker>,
    /// The timeline viewport's vertical offset, written by `on_scroll_offset`.
    pub offset: Rc<Cell<f32>>,
    pub composer: TextEdit,
    pub dark: bool,
    /// Set on the frame a page is prepended: an absolute scroll request from the old offset
    /// would undo the anchoring that keeps the reader's row in place.
    pub just_prepended: bool,
    bench: Option<bench::Run>,
}

impl State {
    fn new() -> State {
        let args = ARGS.get_or_init(Args::default);
        let dataset = Dataset::standard();
        let (loaded_tx, loaded_rx) = mpsc::channel();
        let mut s = State {
            dataset,
            open: 0,
            window_start: 0,
            loading: false,
            loaded_tx,
            loaded_rx,
            waker: None,
            offset: Rc::new(Cell::new(0.0)),
            composer: TextEdit::new(""),
            dark: true,
            just_prepended: false,
            bench: args.bench_scroll.map(bench::Run::new),
        };
        s.open_conversation(0);
        s
    }

    pub fn open_conversation(&mut self, index: usize) {
        self.open = index;
        self.window_start = self.dataset.conversations[index].messages.len().saturating_sub(PAGE);
        self.loading = false;
    }

    pub fn loaded(&self) -> usize {
        self.dataset.conversations[self.open].messages.len() - self.window_start
    }

    /// The visible range of the timeline changed: load the previous page near the top.
    pub fn visible_rows(&mut self, rows: std::ops::Range<usize>) -> bool {
        if rows.start < LOAD_THRESHOLD && self.window_start > 0 && !self.loading {
            if std::env::var_os("BENCH_DEBUG").is_some() {
                eprintln!("debug: load at rows {rows:?} offset {:.0} window_start {}", self.offset.get(), self.window_start);
            }
            self.loading = true;
            let (tx, waker, conversation) = (self.loaded_tx.clone(), self.waker.clone(), self.open);
            std::thread::spawn(move || {
                std::thread::sleep(LOAD_LATENCY);
                let _ = tx.send(conversation);
                if let Some(w) = waker {
                    w();
                }
            });
            return true;
        }
        false
    }

    pub fn send(&mut self) {
        let body = self.composer.text.trim().to_string();
        if body.is_empty() {
            return;
        }
        let conversation = &mut self.dataset.conversations[self.open];
        let last = conversation.messages.last().cloned();
        if let Some(mut m) = last {
            m.id = fixtures::MessageId(m.id.0 + 1);
            m.sender = fixtures::Sender::Me;
            m.sent_at_ms += 1000;
            m.body = body;
            m.image = None;
            m.reply_to = None;
            m.reactions.clear();
            conversation.messages.push(m);
        }
        self.composer.clear();
    }
}

fn setup(s: &mut State, waker: Waker) {
    if s.bench.is_some() {
        waker();
    }
    s.waker = Some(waker);
}

fn poll(s: &mut State, _now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    while let Ok(conversation) = s.loaded_rx.try_recv() {
        if conversation == s.open && s.loading {
            // Prepending keeps the reader's row in place (virtual_rows anchors it).
            s.window_start = s.window_start.saturating_sub(PAGE);
            s.loading = false;
            s.just_prepended = true;
            changed = true;
            if std::env::var_os("BENCH_DEBUG").is_some() {
                eprintln!("debug: prepended, window_start {} offset {:.0}", s.window_start, s.offset.get());
            }
        }
    }
    bench::step(s, tx) || changed
}

fn parse_args() -> Args {
    let mut args = Args::default();
    let mut iter = std::env::args().skip(1).peekable();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--metrics" => args.metrics = true,
            "--bench-scroll" => {
                let step = iter.next_if(|next| !next.starts_with("--"));
                args.bench_scroll = Some(step.and_then(|s| s.parse().ok()).unwrap_or(200.0));
            }
            _ => {} // Rune's own flags (--snap, --scene, ...) are parsed by Rune.
        }
    }
    args
}

fn main() {
    let started = *STARTED.get_or_init(Instant::now);
    let args = ARGS.get_or_init(parse_args);
    let metrics = args.metrics;

    let spec = AppSpec {
        setup: Some(setup),
        poll: Some(poll),
        ..AppSpec::new("Copiale · Rune spike", (1200.0, 800.0), State::new, view::view)
    };
    App::new(spec)
        .on_frame_encoded(move |f| {
            if f.seq() == 0 && metrics {
                eprintln!("metrics: first frame {:?}", f.at().duration_since(started));
                bench::spawn_rss_sampler();
            }
            bench::record_frame(f);
        })
        .run();
}

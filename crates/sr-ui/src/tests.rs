//! Headless checks of the two UI risks: CJK input-method composition in the composer, and a
//! 4000-message timeline that stays cheap. Run with `--release -- --nocapture` for timings.

use std::time::{Duration, Instant};

use rune::{App, Env, Ime, Key, KeyEvent, Mods, Runtime};

use super::*;

fn open() -> Runtime<State> {
    let mut rt = App::new(spec()).headless_runtime((1100.0, 760.0), Env::new(true, 2.0));
    rt.frame(0.0);
    rt.frame(0.0);
    rt
}

fn key(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(0.0);
}

fn compose(rt: &mut Runtime<State>, pinyin: &str, hanzi: &str) {
    // What winit delivers for a pinyin IME: preedit updates, an empty preedit, then the commit.
    for end in 1..=pinyin.len() {
        rt.ime(Ime::Preedit(pinyin[..end].into(), Some((end, end)), Vec::new()));
        rt.frame(0.0);
    }
    assert_eq!(rt.state.composer.preedit().map(|p| p.0), Some(pinyin), "composition shows while typing");
    rt.ime(Ime::Preedit(String::new(), None, Vec::new()));
    rt.ime(Ime::Commit(hanzi.into()));
    rt.frame(0.0);
}

fn mounted_rows(rt: &Runtime<State>, prefix: &str) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.key).filter(|k| k.starts_with(prefix)).collect()
}

fn stats(label: &str, mut d: Vec<Duration>) {
    d.sort();
    let ms = |x: Duration| x.as_secs_f64() * 1000.0;
    let at = |q: f64| ms(d[((d.len() - 1) as f64 * q) as usize]);
    println!(
        "{label}: n={} p50={:.2}ms p95={:.2}ms p99={:.2}ms max={:.2}ms",
        d.len(), at(0.5), at(0.95), at(0.99), ms(*d.last().unwrap())
    );
}

#[test]
fn pinyin_composition_commits_hanzi_and_return_sends_it() {
    let mut rt = open();
    let before = rt.state.thread().len();
    compose(&mut rt, "nihao", "你好");
    assert_eq!(rt.state.composer.text, "你好");
    compose(&mut rt, "shijie", "世界");
    rt.ime(Ime::Commit(" 🌏".into()));
    rt.frame(0.0);
    assert_eq!(rt.state.composer.text, "你好世界 🌏", "commits insert, preedit never does");
    assert_eq!(rt.state.thread().len(), before, "composing sends nothing");

    key(&mut rt, Key::Enter, Mods::default());
    assert_eq!(rt.state.thread().len(), before + 1);
    assert_eq!(rt.state.thread().last().unwrap().body, "你好世界 🌏");
    assert!(rt.state.composer.text.is_empty(), "composer clears after send");
    assert!(mounted_rows(&rt, "c0-out1").contains(&"c0-out1".to_string()), "new message is on screen");
}

#[test]
fn shift_return_breaks_the_line_and_return_sends_both_lines() {
    let mut rt = open();
    let before = rt.state.thread().len();
    key(&mut rt, Key::Text("第一行".into()), Mods::default());
    key(&mut rt, Key::Enter, Mods { shift: true, ..Mods::default() });
    key(&mut rt, Key::Text("line two".into()), Mods::default());
    assert_eq!(rt.state.composer.text, "第一行\nline two");
    assert_eq!(rt.state.thread().len(), before);
    key(&mut rt, Key::Enter, Mods::default());
    assert_eq!(rt.state.thread().last().unwrap().body, "第一行\nline two");
}

#[test]
fn a_4000_message_thread_mounts_only_a_window_and_opens_at_the_end() {
    let rt = open();
    assert_eq!(rt.state.thread().len(), LONG_THREAD);
    let rows = mounted_rows(&rt, "c0-m");
    println!("mounted rows at open: {} of {LONG_THREAD}", rows.len());
    assert!(rows.len() < 300, "virtualized: {} rows mounted", rows.len());
    assert!(rows.contains(&format!("c0-m{}", LONG_THREAD - 1)), "stick_bottom opens at the newest message");
}

#[test]
fn timings_scroll_type_send_and_switch() {
    let mut rt = open();
    let (sx, sy) = rt.find("scroller").expect("timeline viewport");

    // Scroll from the newest message to the oldest with wheel input, timing every frame.
    let mut frames = Vec::new();
    let mut reached_top = false;
    for _ in 0..4000 {
        rt.wheel_xy(sx, sy, 0.0, 400.0);
        let t = Instant::now();
        rt.frame(1.0 / 120.0);
        frames.push(t.elapsed());
        if mounted_rows(&rt, "c0-m0").iter().any(|k| k == "c0-m0") {
            reached_top = true;
            break;
        }
    }
    stats("scroll frame (wheel 400pt)", frames);
    assert!(reached_top, "wheel scrolling reaches the first message");

    // Typing into the composer with the long thread open: each keystroke commits the view.
    let mut keys = Vec::new();
    for ch in "这是一个测试 typing latency check 1234567890".chars() {
        rt.key(KeyEvent { key: Key::Text(ch.to_string()), mods: Mods::default() });
        let t = Instant::now();
        rt.frame(0.0);
        keys.push(t.elapsed());
    }
    stats("keystroke commit", keys);

    // Sending appends a row at the end.
    let mut sends = Vec::new();
    for i in 0..30 {
        rt.state.composer.replace_text(format!("消息 {i}"));
        rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
        let t = Instant::now();
        rt.frame(0.0);
        sends.push(t.elapsed());
    }
    stats("send commit", sends);

    // Switching conversations rebuilds the timeline from scratch.
    let mut switches = Vec::new();
    for i in [1usize, 0, 2, 0, 3, 0, 4, 0] {
        rt.update(|s, _| s.selected = i);
        let t = Instant::now();
        rt.frame(0.0);
        rt.frame(0.0);
        switches.push(t.elapsed());
    }
    stats("conversation switch (2 frames)", switches);
}

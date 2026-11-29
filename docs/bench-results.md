# Rune vs GPUI: results (2026-11-29)

Raw output: [`bench/results/20261129-131030.txt`](../bench/results/20261129-131030.txt) (3 runs each; medians below). Method: [bench/README.md](../bench/README.md). Rerun with `scripts/bench.sh`.

Machine: Apple M1 Ultra, macOS 27.0.1. Windows opened on the main display, 5120×1440 at 1× and 100 Hz (two more displays attached: 120 Hz and 90 Hz Retina).
Builds: release. Rune `15041b2` + rune-kit. GPUI = `gpui-kit` 0.7.3 (GPUI snapshot `gpui-pre` 0.3.9), Copiale's spike. Images off in both (`SPIKE_NO_IMAGES=1`). GPUI in two modes: `plain` (GPUI text, not selectable) and `markdown` (gpui-kit `TextView`, the spike's default). Rune text is selectable.

| Metric | Rune | GPUI plain | GPUI markdown | Better |
|---|---|---|---|---|
| Startup, main() → first frame | **428 ms** | 714 ms | 548 ms | Rune |
| Idle RSS at 10 s | 128 MiB | 127 MiB | **101 MiB** | GPUI |
| Scroll: frame interval p50 | **19.1 ms** (≈50 fps) | 39.6 ms (≈25 fps) | 39.7 ms | Rune |
| Scroll: frame interval p95 | **30.1 ms** | 43.7 ms | 43.6 ms | Rune |
| Scroll: frame interval p99 | **37.0 ms** | 45.0 ms | 45.3 ms | Rune |
| Scroll: worst frame | 189–326 ms | **49–71 ms** | 48–58 ms | GPUI |
| Scroll: frames > 25 ms | **~25%** | 100% | 100% | Rune |
| Scroll: process CPU per frame | **4.5 ms** | 11.1 ms | 11.6 ms | Rune (2.5× less) |
| RSS after full scroll | 154 MiB | **96 MiB** | 143 MiB | GPUI |
| Binary, stripped | 27 MiB | **18 MiB** | 18 MiB | GPUI |

## Reading it

- **Rune uses about 2.5× less CPU per frame and draws twice as many frames.** Frame intervals snap to multiples of the 10 ms refresh: Rune lands on every 2nd refresh, GPUI on every 4th.
- **GPUI has the better worst case and memory.** Rune's few long frames (189–326 ms) coincide with mounting a newly prepended page. After a full scroll Rune holds ~50 MiB more than GPUI's plain mode (Rune keeps text-glyph and layout caches). Rune's binary is 9 MiB larger.
- **Neither reaches 100 Hz on this display.** Rune's own present trace (`--native --trace`) shows presents exactly 20.0 ms apart with ~54 ms from submit to screen, while its CPU per frame is 1–8 ms. So the limit is in GPU/compositor queueing on this 1× ultrawide setup, not in building frames. Expect both to do better on a Retina 120 Hz display; the ranking by CPU per frame should hold. Not measured yet.
- GPUI's content is ~48% taller with the same data (larger type and padding), so it scrolls 2393 frames to Rune's 1620. That gives GPUI less content per frame, which favours GPUI in the per-frame numbers.

## Caveats

- One machine, one display configuration, 3 runs each.
- gpui-kit 0.7.3 pins an older GPUI snapshot; Zed's current GPUI may be faster.
- The GPUI spike was written and tuned by the Copiale team. The Rune port was written in an hour for this benchmark. Neither was optimised specially for this test.
- Each framework is driven through its own per-frame programmatic path: GPUI `scroll_by` + `on_next_frame`; Rune `Tx::scroll_to_y` + `wake_after(0)` from `poll`, skipping the scroll on the one frame a page is prepended. Real wheel or trackpad scrolling in Rune is renderer-owned and costs no view commit, so this test is, if anything, pessimistic for Rune.
- Images were off. Image decoding and caching is application code in both and wasn't compared.

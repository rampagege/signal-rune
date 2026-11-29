# UI framework benchmark: Rune vs GPUI

Same machine, same data, same measurement.

- `fixtures/`: Copiale's deterministic chat dataset (10,000 messages, 20 conversations; the open one has 4,000). Copied unchanged from [korba/copiale](https://codeberg.org/korba/copiale) `spikes/fixtures` at the rev in `COPIALE_REV`, AGPL-3.0.
- `gpui-spike/`: Copiale's GPUI + gpui-kit chat prototype (`spikes/gpui`), same rev. Patches, marked `signal-rune bench patch`: RSS via `ps` on macOS (no `/proc`), and process CPU time (getrusage) during the scroll bench.
- `../crates/sr-bench-rune/`: the same prototype on Rune, rendering the same row content, with the same paging (200 messages per page, 30 ms simulated load latency, load when within 20 rows of the top), window size and scroll bench.

Scroll bench (both): from the newest message, scroll up 200 px every frame, loading older pages as needed, until the oldest message is at the top. Reports intervals between frames (p50/p95/p99/max, frames > 25 ms), process CPU time during the fling, and RSS afterwards.

Run everything: `scripts/bench.sh` (results in `bench/results/`).

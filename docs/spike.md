# Spike: Signal client on Rune + presage

Date: 2026-11-29. Machine: Apple Silicon Mac (20 cores, 64 GB), macOS, Rust 1.99.1.

Goal: before committing to a native Signal desktop client, check the riskiest parts:

1. Rune and presage build together.
2. presage still talks to Signal's production servers (linking, then sync/send/receive).
3. Rune handles a long chat timeline smoothly.
4. Rune handles Chinese input-method composition and chat-style Return in the composer.

## Stack

| Layer | Choice | Pin |
|---|---|---|
| UI | [anomalyco/rune](https://github.com/anomalyco/rune) + rune-kit (MIT) | `15041b2` (same as opencode-rune) |
| Signal protocol | [whisperfish/presage](https://github.com/whisperfish/presage) + presage-store-sqlite (AGPL-3.0) | `529da9b` (upstream HEAD, 2026-11-28) |
| Local store | SQLCipher (whisperfish rusqlite fork) | `2a42b33` |

The project is AGPL-3.0-only, as presage and libsignal require.

## Results

| # | Check | Result | Evidence |
|---|---|---|---|
| 1 | Rune + presage in one workspace | **Pass.** One `Cargo.lock`, 782 packages, no version or `links` conflicts. The `[patch.crates-io]` blocks for Rune and SQLCipher coexist. | `Cargo.toml`, `cargo fetch` |
| 2a | Provisioning against production | **Pass.** The server returned a provisioning URL in 772 ms; the QR rendered. | `sr-link link` with a throwaway store |
| 2b | Finish linking (phone scan) | **Pass.** Linked as device 4, 34 s including the human scan. | `scripts/link.sh` |
| 2c | Storage-service sync | **Pass.** 2.3 s, 9 contacts. Empty offline queue drained in 0.3 s. | `sr-link sync` |
| 2d | Receive in real time | **Pass.** Phone-sent sync transcript, incoming text, delivery/read receipts and typing all arrive live. | `sr-link listen` |
| 2e | Send | **Pass.** Note to Self arrived on the phone; send took 3.2 s on the first send (includes fetching pre-keys for the account's other devices). | `scripts/send-self.sh` |
| 3 | 4000-message timeline | **Pass.** 38 rows mounted out of 4000. Opens at the newest message. Wheel scroll from newest to oldest: 776 frames, CPU p50 0.67 ms, p95 0.88 ms, max 2.03 ms. | `tests::timings_*`, `tests::a_4000_*` |
| 4a | Pinyin IME composition | **Pass.** Preedit shows and is never inserted; commits insert 你好 / 世界 / emoji. | `tests::pinyin_*` |
| 4c | Real IME in a real window (manual) | **Pass.** The user typed in the `sr-ui` window with their usual input method. Words that stall in official Signal Desktop (Electron) were smooth in Rune. | manual, 2026-11-29 |
| 4b | Return sends, Shift+Return breaks the line | **Pass.** Rune's text input does this natively (`on_submit`). | `tests::shift_return_*` |
| — | Typing with a 4000-message thread open | Keystroke commit p50 0.27 ms, p95 0.39 ms (rows are memoized) | `tests::timings_*` |
| — | Send (append a row) | Commit p50 0.34 ms, p95 0.51 ms | `tests::timings_*` |
| — | Switch conversation | p50 1.5 ms, max 3.5 ms (two frames) | `tests::timings_*` |
| — | CJK, mixed scripts, ZWJ emoji | Correct: system font fallback (PingFang, Apple Color Emoji); 👨‍👩‍👧 renders as one glyph | `docs/assets/chat-*.png` |
| — | Release binary | `sr-ui` 27.6 MiB stripped; `sr-link` 25.2 MiB | `cargo build --release` |
| — | Headless start → first frame | ~27 ms first frame, 0.12 s whole process; peak RSS ≈ 89 MiB with the fixture loaded | `--snap --first-pixels` under `/usr/bin/time -l` |
| — | Build times | Clean debug build of the UI crate 46 s; release build of both 86 s | |

Caveats:

- Frame times are headless CPU (view, layout, scene build). They don't include GPU raster or presentation; Rune's `--native --trace` measures those on a real display.
- The IME tests inject the event sequence winit delivers. They don't drive a real macOS input method; a quick manual check in the window is still worth doing.
- RSS is from a headless run, not a windowed one.

![dark](assets/chat-dark.png)

## Rune observations

- Everything a chat UI needs already exists: `virtual_rows` with `stick_bottom` and scroll anchoring, `memo`, selectable text across rows (`selection_group`), IME preedit/commit, `TextArea::auto_grow`, file dialogs, drag and drop, native menus, tray, keychain (`rune::credentials`), notifications (`rune-notify`), audio playback and recording (`rune-media`).
- Headless tooling is strong: `--snap`, `--tree`, `--script`, and a `Runtime` you can drive from `cargo test`. Every UI claim above is a test.
- Risks: pre-release, so we pin a `dev` rev and bump deliberately. Single vendor. Issues only, no PRs.

## presage observations

- Upstream is very active (storage-service sync, delivery receipts, stories and long messages all landed 2026-11-26..28).
- Copiale (GPUI + presage) still carries ~19 patches (deferred acks, retry requests, group create, …), some of them not upstream. Expect to need some of the same for reliable delivery.
- The futures are `!Send`: run presage on its own thread with a `LocalSet`, and bridge to the UI with channels and the Rune waker.

## Next

Findings from the live run, already fixed in `sr-link`: newer Signal clients fill only `destinationServiceIdBinary` in sync transcripts (we read the string field first), and timestamps are now shown in local time. Still to handle in the real client: presage's `OnNewIdentity::Trust` auto-trusts identity changes (logged `trusting new identity`); the client needs safety-number/identity-change UX instead.

1. ~~**Finish linking.**~~ Done 2026-11-29 (see 2b–2e). To repeat it:

   ```sh
   cd ~/sourcetree2026/signal-rune
   read -s SR_DB_PASSPHRASE && export SR_DB_PASSPHRASE   # type a passphrase for the local store
   ./target/release/sr-link link        # scan: Signal > Settings > Linked devices > Link new device
   ./target/release/sr-link sync        # drain the queue
   ./target/release/sr-link contacts
   ./target/release/sr-link send --to <ACI-UUID> "你好 from Rune"
   ./target/release/sr-link listen      # send from the phone and watch it arrive
   ```

   Record the link time, sync time and whether send/receive works both ways. Unlink "signal-rune spike" from the phone afterwards.
2. Join the two halves: a presage thread feeding the Rune timeline (real contacts and messages, send from the composer).
3. Decide from the evidence whether to start the MVP.

## UI framework benchmark (Rune vs GPUI)

Like-for-like port of Copiale's GPUI chat spike to Rune. Same data, paging and scroll bench, on this Mac. Results: [docs/bench-results.md](bench-results.md). Summary: Rune starts faster (428 vs 548–714 ms), uses ~2.5× less CPU per scroll frame, and draws ~2× the frames. GPUI has the better worst-case frame, lower memory after scrolling (96–143 vs 154 MiB) and a smaller binary (18 vs 27 MiB). On this 1× 100 Hz display neither reaches full refresh.

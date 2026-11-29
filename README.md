# signal-rune

`sr` — a self-use, unofficial Signal desktop client for macOS: [Rune](https://github.com/anomalyco/rune)
for the UI, [presage](https://github.com/whisperfish/presage) for the Signal protocol. It links to an
existing account as a secondary device, like Signal Desktop. Not affiliated with Signal Messenger LLC.

## Install

Download `sr-<version>.zip` from [Releases](../../releases), unzip, move `sr.app` to
`~/Applications`, open it and scan the QR code with Signal on your phone
(Settings → Linked devices). Later versions install themselves (Settings → 关于 → 软件更新).

Or build it: `scripts/install-app.sh` (Rust toolchain from `rust-toolchain.toml`).

## Releases

Bump `[workspace.package] version` in `Cargo.toml`, write `docs/releases/<version>.md`, commit,
then `scripts/release.sh`. The app only installs releases whose zip is signed with the update key
(`sr-app --release-keygen`, kept outside the repo); its public half is in `crates/sr-app/src/update.rs`.

## Layout

| Path | What |
|---|---|
| `crates/sr-app` | the app |
| `crates/sr-backend`, `crates/sr-ui`, `crates/sr-bench-rune`, `bench/` | the early spike and benchmarks ([docs/spike.md](docs/spike.md)) |

AGPL-3.0-only.

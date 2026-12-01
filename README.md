<p align="center"><img src="crates/sr-app/assets/icon.svg" width="128" height="128" alt="sr"></p>

<h1 align="center">sr</h1>

<p align="center">
An unofficial, self-use Signal desktop client for macOS: <a href="https://github.com/anomalyco/rune">Rune</a> for the UI,
<a href="https://github.com/whisperfish/presage">presage</a> for the Signal protocol.<br>
Not affiliated with Signal Messenger LLC.
</p>

<p align="center"><b>English</b> · <a href="README.zh-CN.md">简体中文</a></p>

![sr](docs/assets/sr-en.png)

sr links to your existing Signal account as a secondary device, as Signal Desktop does; your phone stays the
primary device.

## Features

- **Messages**: formatting (bold, italic, strikethrough, monospace, spoilers), @mentions, replies, reactions, edits,
  delete for everyone, forwarding, multi-select, pinned messages, polls, message info (delivered / read by whom),
  retry sending what failed
- **Media**: photos and videos viewed in the app, files, stickers, GIFs, voice messages (review before sending,
  1×/1.5×/2× playback)
- **Groups**: create, rename, change the photo, members and admins, member labels, group links, leave
- **Privacy**: disappearing and view-once messages, message requests, blocking, an encrypted local store, an optional
  app lock
- **Calls** (experimental): one-to-one voice calls, with a call screen that shrinks to a pill over the chat, the
  call log in the chat (call back, call again) and on your phone, and the microphone and speakers to use
- **AI**: a summary of a chat's unread messages, and voice messages turned into words, on this Mac (Apple's
  on-device models, macOS 26+) or with your own key for Claude, Grok, Muse Spark or any OpenAI-compatible service.
  See [docs/ai.md](docs/ai.md)
- **AI agents** (off until you turn it on): Claude Code, Codex and other agents on this Mac read the chats you
  share with them and send for you over MCP (`sr mcp`); what they want to send waits in the Agent chat for you to
  confirm, unless you let them send on their own (Settings → AI). See [docs/agent.md](docs/agent.md)
- Search across chats or within one, archive, the phone's chat folders, per-chat drafts, keyboard shortcuts
- **Appearance**: eight themes, each light and dark (or as the system is), and an accent colour; the chat list
  folds away, and a narrow window shows one column
- Chinese and English interface, following the system language (Settings → General → Language)
- Updates itself from signed GitHub releases

Not included: video and group calls, stories, payments.

## Install

Requires macOS 13 or later on Apple Silicon.

1. Download `sr-<version>.zip` from [Releases](../../releases) and unzip it.
2. Move `sr.app` to Applications.
3. First launch only: releases are signed but not notarized by Apple, so macOS blocks a downloaded copy. Open it
   once, then System Settings → Privacy & Security → **Open Anyway**. Or in Terminal:
   `xattr -dr com.apple.quarantine /Applications/sr.app`
4. Choose a passphrase for the local store, then scan the code with Signal on your phone (Settings → Linked devices →
   Link new device). To bring your history along, choose "Transfer message history" on the phone after scanning.

Later versions install themselves (Settings → About → Software update), without step 3.

## What sr connects to

- Signal's servers, for everything Signal does.
- Giphy, only when you open the GIF picker, through Signal's content proxy (Giphy sees the search, not your IP).
- The website a link you send points to: with link previews on (the phone's setting), sr fetches that page directly
  to build the preview, so the site sees your IP.
- In a call: the other person's device, directly, so each side sees the other's IP address; or only
  Signal's relay servers, with "Always relay calls" on (Settings → Calls) and with anyone whose
  chat you haven't accepted.
- GitHub, to check for and download updates.

AI agents reach sr only from this Mac, through a socket only your account can open, and only while you allow it
(Settings → AI). What an agent reads goes wherever that agent sends it (Claude Code, for one, sends it to its model).

No telemetry. Messages, keys and downloaded attachments stay on your Mac, encrypted; videos and voice messages are
decrypted to a temporary folder while they play, emptied at the next launch. The diagnostics log
(`~/Library/Logs/sr/diag.log`) records counts and states, never message content.

The attachment cache's key, and the store passphrase when you keep it there, are in one item of your login
Keychain. macOS knows an app without an Apple developer team only by its code hash, so it would ask for your login
password after every update. Instead the version that is leaving hands the item's contents to the version replacing
it: only to a program signed with the same certificate, and that one keeps them in a Keychain item of its own. The
Keychain still asks once when a version wasn't there to hand them over (the app replaced by hand, say).

## Build from source

With the Rust toolchain from `rust-toolchain.toml`: `scripts/install-app.sh` builds sr and installs it as
`~/Applications/sr.app`. The first run adds a self-signed code-signing identity, "sr release", to your login
keychain.

## Releases

For maintainers. Bump `[workspace.package] version` in `Cargo.toml`, write `docs/releases/<version>.md`, commit,
then run `scripts/release.sh`. It publishes only a build whose memory stays within budget
(`scripts/mem-check.sh`: a 300-photo chat scrolled through, headless). The app installs only releases whose zip is signed with the update key
(`sr-app --release-keygen`, kept outside the repo). Its public half is in `crates/sr-app/src/update.rs`.

## Layout

| Path | What |
|---|---|
| `crates/sr-app` | the app |
| `crates/sr-backend`, `crates/sr-ui`, `crates/sr-bench-rune`, `bench/` | the early spike and benchmarks ([docs/spike.md](docs/spike.md)) |

## License

AGPL-3.0-only. The app icon is original artwork for sr.

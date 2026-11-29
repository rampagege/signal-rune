#!/usr/bin/env bash
# Send a test message to Note to Self from sr-link, then listen for replies.
set -eu
cd "$(dirname "$0")/.."
BIN=./target/release/sr-link
if [ -z "${SR_DB_PASSPHRASE:-}" ]; then
  printf '输入刚才设的本地库口令（输入不显示）: '
  read -rs SR_DB_PASSPHRASE; echo
  export SR_DB_PASSPHRASE
fi
"$BIN" send --to self "你好 from Rune 🎉 $(date '+%H:%M:%S')"
echo; echo "== 去手机 Signal 的「Note to Self / 备忘」看这条消息；在手机上给任何人发消息，这里会显示。Ctrl-C 退出。"
"$BIN" listen

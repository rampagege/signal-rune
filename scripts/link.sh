#!/usr/bin/env bash
# Link sr-link to a Signal account, sync, list contacts, then listen for messages.
set -eu
cd "$(dirname "$0")/.."
BIN=./target/release/sr-link
if [ -z "${SR_DB_PASSPHRASE:-}" ]; then
  printf '给本地加密库设一个口令（输入不显示，回车确认）: '
  read -rs SR_DB_PASSPHRASE; echo
  export SR_DB_PASSPHRASE
fi
"$BIN" link
echo; echo "== 同步联系人和离线消息…"
"$BIN" sync
echo; echo "== 联系人"
"$BIN" contacts
echo; echo "== 实时监听：用手机发条消息（发给谁都行），这里会显示。Ctrl-C 退出。"
"$BIN" listen

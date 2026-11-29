#!/usr/bin/env bash
# Check whether a passphrase opens the local store (sr-link, the tool that created it).
cd "$(dirname "$0")/.."
printf '输入口令（输入不显示）: '; read -rs SR_DB_PASSPHRASE; echo
echo "你输入了 ${#SR_DB_PASSPHRASE} 个字符"
export SR_DB_PASSPHRASE
if ./target/release/sr-link contacts >/dev/null 2>/tmp/sr-check.$$; then echo "✅ 口令正确，能打开本地库"; else echo "❌ 打不开：$(tail -1 /tmp/sr-check.$$)"; fi
rm -f /tmp/sr-check.$$

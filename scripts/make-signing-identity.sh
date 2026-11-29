#!/usr/bin/env bash
# A stable code-signing identity for sr, "sr release": self-signed, so its name carries no
# personal details (an Apple Development certificate embeds the account's name or email in
# every binary it signs), and the Keychain's "Always Allow" survives updates signed with it.
# Run once per Mac; does nothing if the identity exists.
set -euo pipefail
NAME="sr release"
if security find-certificate -c "$NAME" >/dev/null 2>&1; then
  echo "\"$NAME\" already in the keychain"
  exit 0
fi
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
cat > "$WORK/req.cnf" <<CNF
[req]
distinguished_name = dn
x509_extensions = ext
prompt = no
[dn]
CN = $NAME
[ext]
basicConstraints = critical,CA:false
keyUsage = critical,digitalSignature
extendedKeyUsage = critical,codeSigning
CNF
# LibreSSL (macOS's own) writes a PKCS#12 the Keychain can import.
/usr/bin/openssl req -x509 -newkey rsa:2048 -nodes -days 3650 -sha256 \
  -keyout "$WORK/key.pem" -out "$WORK/cert.pem" -config "$WORK/req.cnf" 2>/dev/null
PASS="$(/usr/bin/openssl rand -hex 16)"
/usr/bin/openssl pkcs12 -export -inkey "$WORK/key.pem" -in "$WORK/cert.pem" -name "$NAME" \
  -out "$WORK/id.p12" -passout "pass:$PASS"
# codesign may use the key without asking.
security import "$WORK/id.p12" -k "$HOME/Library/Keychains/login.keychain-db" -P "$PASS" -T /usr/bin/codesign >/dev/null
echo "added \"$NAME\" to the login keychain"

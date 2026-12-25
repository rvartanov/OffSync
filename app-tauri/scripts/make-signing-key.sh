#!/usr/bin/env bash
# macOS: make a certificate of your own to sign OffSync with. macOS remembers "Always allow" for the
# keychain by signature, and without a certificate every build has another one.
# The key stays on this Mac, in a keychain of its own. Your login keychain is not touched.
#
# Usage: app-tauri/scripts/make-signing-key.sh
set -euo pipefail
umask 077

[ "$(uname)" = Darwin ] || { echo "This is only for macOS." >&2; exit 1; }
dir=${OFFSYNC_SIGNING:-$HOME/.config/offsync-signing}
[ ! -e "$dir" ] || { echo "There is one already: $dir" >&2; exit 1; }

work=$(mktemp -d)
new=$work/new
trap 'rm -rf "$work"' EXIT
mkdir "$new"
cat > "$work/settings" <<'SETTINGS'
[req]
distinguished_name = name
x509_extensions = use
prompt = no
[name]
CN = OffSync local build
[use]
basicConstraints = critical,CA:false
keyUsage = critical,digitalSignature
extendedKeyUsage = critical,codeSigning
SETTINGS
/usr/bin/openssl rand -hex 24 > "$new/password"
/usr/bin/openssl req -x509 -newkey rsa:2048 -nodes -days 7300 -config "$work/settings" \
  -keyout "$work/key.pem" -out "$work/cert.pem" 2>/dev/null
/usr/bin/openssl pkcs12 -export -inkey "$work/key.pem" -in "$work/cert.pem" \
  -out "$work/both.p12" -passout "file:$new/password"
/usr/bin/openssl x509 -in "$work/cert.pem" -noout -fingerprint -sha1 | sed 's/.*=//; s/://g' > "$new/identity"

pass=$(cat "$new/password")
keychain=$new/signing.keychain-db
security create-keychain -p "$pass" "$keychain"
security set-keychain-settings "$keychain"
security unlock-keychain -p "$pass" "$keychain"
security import "$work/both.p12" -k "$keychain" -P "$pass" -T /usr/bin/codesign >/dev/null
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$pass" "$keychain" >/dev/null
security lock-keychain "$keychain"
mkdir -p "$(dirname "$dir")"
mv "$new" "$dir"
echo "Made: $dir. build-local.sh signs with it from now on."

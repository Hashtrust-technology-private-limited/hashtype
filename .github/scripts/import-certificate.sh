#!/usr/bin/env bash
# Puts a signing certificate (a base64-encoded .p12 in CERTIFICATE, with its password in
# CERTIFICATE_PASSWORD) into a keychain made for this build, and prints the identity to
# sign with on the last line. Works for an Apple Developer ID certificate and for one
# made with scripts/make-signing-certificate.sh.
set -euo pipefail

keychain="$RUNNER_TEMP/signing.keychain-db"
keychain_password=$(openssl rand -hex 16)
p12="$RUNNER_TEMP/certificate.p12"

printf '%s' "$CERTIFICATE" | base64 --decode > "$p12"
security create-keychain -p "$keychain_password" "$keychain"
security set-keychain-settings -lut 21600 "$keychain"
security unlock-keychain -p "$keychain_password" "$keychain"
security import "$p12" -f pkcs12 -k "$keychain" -P "$CERTIFICATE_PASSWORD" -T /usr/bin/codesign > /dev/null
rm -f "$p12"
# Lets codesign use the key without a prompt nobody is there to answer.
security set-key-partition-list -S apple-tool:,apple: -s -k "$keychain_password" "$keychain" > /dev/null
# shellcheck disable=SC2046
security list-keychains -d user -s "$keychain" $(security list-keychains -d user | tr -d '"')

identity=$(security find-identity -p codesigning "$keychain" | awk '/^ *1\)/ { print $2; exit }')
if [ -z "$identity" ]; then
  echo "The certificate holds no identity that can sign code." >&2
  exit 1
fi
echo "$identity"

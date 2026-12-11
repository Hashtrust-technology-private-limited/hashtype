#!/usr/bin/env bash
# Makes a code-signing certificate of our own, for signing the Mac app without the Apple
# Developer Program. macOS still warns that it cannot check the developer, but every
# release signed with this certificate counts as the same app, so the Accessibility and
# Microphone permissions carry over from one version to the next.
#
# Usage: make-signing-certificate.sh <out.p12> <password> [name]
set -euo pipefail

out=${1:?Where to write the .p12 file}
password=${2:?The password to protect it with}
name=${3:-Hashtype (Hashtrust, self-signed)}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

cat > "$work/openssl.cnf" <<'CNF'
[req]
distinguished_name = dn
x509_extensions = v3
[dn]
[v3]
basicConstraints = critical,CA:false
keyUsage = critical,digitalSignature
extendedKeyUsage = critical,codeSigning
CNF

openssl req -x509 -newkey rsa:2048 -nodes -days 3650 \
  -subj "/CN=$name" -config "$work/openssl.cnf" \
  -keyout "$work/key.pem" -out "$work/cert.pem" 2>/dev/null

# The older ciphers are the ones the macOS keychain can read from every OpenSSL version.
openssl pkcs12 -export -name "$name" \
  -inkey "$work/key.pem" -in "$work/cert.pem" \
  -keypbe PBE-SHA1-3DES -certpbe PBE-SHA1-3DES -macalg sha1 \
  -passout "pass:$password" -out "$out"
chmod 600 "$out"
echo "Made the certificate \"$name\", good for ten years: $out"

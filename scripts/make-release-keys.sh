#!/usr/bin/env bash
# Makes the two keys a Hashtype release is signed with, once, on a maintainer's computer:
#
#   1. A code-signing certificate of our own for the Mac app (see make-signing-certificate.sh).
#   2. The update key. The app only installs an update signed with it.
#
# Both are written to a folder outside the repository. Keep that folder safe and backed
# up: a release signed with different keys is a different app to macOS, and cannot be
# installed as an update by the versions people already have.
#
# Usage: scripts/make-release-keys.sh [--github] [folder]
#   --github   also create the "release" environment on GitHub and store the secrets
#              there, using the gh command line tool. If the folder already holds keys,
#              those are stored and no new ones are made.
#   folder     where to keep the keys (default: ~/hashtype-release-keys)
set -euo pipefail
umask 077

github=false
if [ "${1:-}" = "--github" ]; then
  github=true
  shift
fi
out=${1:-$HOME/hashtype-release-keys}
root=$(cd "$(dirname "$0")/.." && pwd)
repo=Hashtrust-technology-private-limited/hashtype

mkdir -p "$out"
chmod 700 "$out"
# As a full path, so it means the same folder from wherever a command runs.
out=$(cd "$out" && pwd)

if [ -e "$out/certificate.p12" ] || [ -e "$out/updater.key" ]; then
  if ! $github; then
    echo "There are already keys in $out. Making new ones would break updates for everyone" >&2
    echo "who has Hashtype installed, so nothing was changed. To store these keys on GitHub," >&2
    echo "run this again with --github." >&2
    exit 1
  fi
  for file in certificate.p12 certificate-password.txt updater.key updater.key.pub updater-key-password.txt; do
    if [ ! -s "$out/$file" ]; then
      echo "$out holds some keys but not $file, so nothing was changed." >&2
      exit 1
    fi
  done
  echo "Using the keys already in $out."
else
  openssl rand -hex 24 > "$out/certificate-password.txt"
  openssl rand -hex 24 > "$out/updater-key-password.txt"
  P12_PASSWORD=$(cat "$out/certificate-password.txt") "$root/scripts/make-signing-certificate.sh" "$out/certificate.p12"
  (cd "$root" && pnpm tauri signer generate --ci -p "$(cat "$out/updater-key-password.txt")" -w "$out/updater.key" > /dev/null)
  chmod 600 "$out/updater.key"
fi
public_key=$(cat "$out/updater.key.pub")

# The public half goes into the app, so it can check an update before installing it.
node -e '
  const fs = require("fs");
  const path = process.argv[1];
  const conf = JSON.parse(fs.readFileSync(path, "utf8"));
  conf.plugins.updater.pubkey = process.argv[2];
  fs.writeFileSync(path, JSON.stringify(conf, null, 2) + "\n");
' "$root/src-tauri/tauri.conf.json" "$public_key"

if $github; then
  # Only a release build may read the secrets: a tag like v0.1.0, or the Release
  # workflow started by hand on main. The limits go on before any secret does, and
  # a limit that cannot be set stops the script.
  policies="repos/$repo/environments/release/deployment-branch-policies"
  gh api -X PUT "repos/$repo/environments/release" \
    -F "deployment_branch_policy[protected_branches]=false" \
    -F "deployment_branch_policy[custom_branch_policies]=true" > /dev/null
  existing=$(gh api "$policies" --jq '.branch_policies[] | "\(.type // "branch") \(.name)"')
  allow() {
    if ! grep -qxF "$1 $2" <<< "$existing"; then
      gh api -X POST "$policies" -f "name=$2" -f "type=$1" > /dev/null
    fi
  }
  allow branch main
  allow tag "v*"
  base64 < "$out/certificate.p12" | tr -d '\n' | gh secret set APPLE_CERTIFICATE --env release --repo "$repo"
  tr -d '\n' < "$out/certificate-password.txt" | gh secret set APPLE_CERTIFICATE_PASSWORD --env release --repo "$repo"
  gh secret set TAURI_SIGNING_PRIVATE_KEY --env release --repo "$repo" < "$out/updater.key"
  tr -d '\n' < "$out/updater-key-password.txt" | gh secret set TAURI_SIGNING_PRIVATE_KEY_PASSWORD --env release --repo "$repo"
  echo "Stored four secrets in the \"release\" environment of $repo."
else
  cat <<NOTE

Add these four secrets to an environment named "release" on GitHub
(Settings, Environments), or run this script again with --github to store these keys:

  APPLE_CERTIFICATE                    base64 < "$out/certificate.p12"
  APPLE_CERTIFICATE_PASSWORD           the line in "$out/certificate-password.txt"
  TAURI_SIGNING_PRIVATE_KEY            the contents of "$out/updater.key"
  TAURI_SIGNING_PRIVATE_KEY_PASSWORD   the line in "$out/updater-key-password.txt"
NOTE
fi

cat <<NOTE

The keys are in $out. Back that folder up somewhere safe, such as a password manager.

The update key's public half is now in src-tauri/tauri.conf.json. Commit that change:

  $public_key
NOTE

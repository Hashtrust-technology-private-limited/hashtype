#!/usr/bin/env bash
# Runs `pnpm tauri build` with the arguments given, and decides whether the build also
# makes the signed files the app updates itself from.
#
#   On a pull request   a throwaway update key is made, so that part of the build is
#                       tried out. Nothing built there is ever released.
#   With the update key the real files are made. The key is the TAURI_SIGNING_PRIVATE_KEY
#                       secret, passed in here as UPDATER_KEY.
#   With neither        the build has no update files and the app cannot update itself.
set -euo pipefail

temp=${RUNNER_TEMP:-$(mktemp -d)}
override="$temp/updater.conf.json"
conf=src-tauri/tauri.conf.json

if [ "${GITHUB_EVENT_NAME:-}" = "pull_request" ]; then
  echo "Pull request: making update files with a throwaway key."
  pnpm tauri signer generate --ci -p throwaway -f -w "$temp/throwaway.key" > /dev/null
  export TAURI_SIGNING_PRIVATE_KEY="$temp/throwaway.key"
  export TAURI_SIGNING_PRIVATE_KEY_PASSWORD=throwaway
  node -e '
    const fs = require("fs");
    const pubkey = fs.readFileSync(process.argv[1], "utf8").trim();
    const override = { bundle: { createUpdaterArtifacts: true }, plugins: { updater: { pubkey } } };
    fs.writeFileSync(process.argv[2], JSON.stringify(override));
  ' "$temp/throwaway.key.pub" "$override"
elif [ -n "${UPDATER_KEY:-}" ]; then
  if [ -z "$(node -p "(require('./$conf').plugins?.updater?.pubkey || '').trim()")" ]; then
    echo "The update key is set, but $conf has no public key to go with it." >&2
    echo "Run scripts/make-release-keys.sh and commit the change it makes." >&2
    exit 1
  fi
  echo "Making update files with the project's update key."
  export TAURI_SIGNING_PRIVATE_KEY="$UPDATER_KEY"
  export TAURI_SIGNING_PRIVATE_KEY_PASSWORD="${UPDATER_KEY_PASSWORD:-}"
  echo '{"bundle":{"createUpdaterArtifacts":true}}' > "$override"
else
  echo "No update key: this build has no update files."
fi
unset UPDATER_KEY UPDATER_KEY_PASSWORD

if [ -f "$override" ]; then
  pnpm tauri build "$@" --config "$override"
else
  pnpm tauri build "$@"
fi

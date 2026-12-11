#!/usr/bin/env python3
"""Writes latest.json, the file Hashtype reads to learn about a new version.

Each download the app can update from has a signature next to it (`<file>.sig`), made
with the project's update key during the build. This gathers them into one file that
says, for each kind of install, where the new version is and what its signature is.

Usage: latest_json.py <folder with the downloads> <version> <owner/repo> [tauri.conf.json]

With the configuration file given, the signatures must come from the key whose public
half is in it. An app only installs an update signed with the key it was built with, so
a release signed with any other key would be refused by every copy already installed.
"""
import base64
import json
import sys
from datetime import datetime, timezone
from pathlib import Path

# The kinds of install the app asks for, and the file each one updates from.
KINDS = {
    ".app.tar.gz": ["darwin-aarch64", "darwin-aarch64-app"],
    ".exe": ["windows-x86_64", "windows-x86_64-nsis"],
    ".AppImage": ["linux-x86_64", "linux-x86_64-appimage"],
    ".deb": ["linux-x86_64-deb"],
    ".rpm": ["linux-x86_64-rpm"],
}


def key_id(minisign_text: str) -> bytes:
    """The eight bytes that name a key, from a public key or a signature in minisign form."""
    lines = [line for line in minisign_text.splitlines() if line.strip()]
    return base64.b64decode(lines[1])[2:10]


def build(folder: Path, version: str, repo: str, public_key: str | None) -> dict | None:
    signatures = sorted(folder.rglob("*.sig"))
    if not signatures:
        return None
    expected = key_id(base64.b64decode(public_key).decode()) if public_key else None
    platforms = {}
    for sig in signatures:
        name = sig.name[: -len(".sig")]
        kind = next((k for k in KINDS if name.endswith(k)), None)
        if kind is None:
            continue
        if not (sig.parent / name).is_file():
            raise SystemExit(f"{sig.name} has no download next to it.")
        signature = sig.read_text().strip()
        if expected and key_id(base64.b64decode(signature).decode()) != expected:
            raise SystemExit(
                f"{name} was not signed with the update key in tauri.conf.json. "
                "Installed copies of Hashtype would refuse this release."
            )
        entry = {
            "signature": signature,
            "url": f"https://github.com/{repo}/releases/download/v{version}/{name}",
        }
        for platform in KINDS[kind]:
            if platform in platforms:
                raise SystemExit(f"Two downloads for {platform}.")
            platforms[platform] = entry
    missing = [p for names in KINDS.values() for p in names if p not in platforms]
    if missing:
        raise SystemExit("No signed download for: " + ", ".join(missing))
    return {
        "version": version,
        "notes": f"https://github.com/{repo}/releases/tag/v{version}",
        "pub_date": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "platforms": platforms,
    }


def main() -> None:
    folder, version, repo = Path(sys.argv[1]), sys.argv[2], sys.argv[3]
    public_key = None
    if len(sys.argv) > 4:
        public_key = json.loads(Path(sys.argv[4]).read_text())["plugins"]["updater"]["pubkey"].strip()
    latest = build(folder, version, repo, public_key or None)
    if latest is None:
        if public_key:
            raise SystemExit(
                "The app has an update key, but this build made no update files. "
                "Is the TAURI_SIGNING_PRIVATE_KEY secret in the release environment?"
            )
        print("No update files in this build, so no latest.json.")
        return
    (folder / "latest.json").write_text(json.dumps(latest, indent=2) + "\n")
    print(json.dumps({**latest, "platforms": sorted(latest["platforms"])}, indent=2))


if __name__ == "__main__":
    main()

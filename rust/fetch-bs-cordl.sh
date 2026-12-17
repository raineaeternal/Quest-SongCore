#!/usr/bin/env bash
# Fetches the Beat Saber bindings into rust/bs_cordl.
#
# Pinned to the head of QuestPackageManager/bs-cordl-rust#1 (BS 1.47.0_38915),
# which is not merged yet. Move to the official repo once it is.
set -euo pipefail

url=https://github.com/FrozenAlex/bs-cordl-rust.git
rev=b9278e0f1c76f88c9a47cf5e406d51aaa20946f5

dest="$(cd "$(dirname "$0")" && pwd)/bs_cordl"
if [[ -e $dest || -L $dest ]]; then
    echo "$dest already exists; remove it to fetch again"
    exit 0
fi

# Work beside the destination, so a failed fetch leaves no half-made crate.
tmp="$(mktemp -d "$dest.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT

git -C "$tmp" init -q
git -C "$tmp" fetch -q --depth 1 "$url" "$rev"
git -C "$tmp" checkout -q FETCH_HEAD

# The crate turns on quest-hook's inline_hook backend. SongCore hooks through
# flamingo, quest-hook allows only one, and Cargo cannot turn a feature off
# from outside.
backend=', "inline_hook", "retour"]'
if ! grep -qF "$backend" "$tmp/Cargo.toml"; then
    echo "bs_cordl no longer asks for inline_hook as expected; update $0" >&2
    exit 1
fi
sed -i "s/$(printf '%s' "$backend" | sed 's/[][\.*^$/]/\\&/g')/]/" "$tmp/Cargo.toml"

mv "$tmp" "$dest"
echo "Fetched bs_cordl $rev into $dest"

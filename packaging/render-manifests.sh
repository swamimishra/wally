#!/usr/bin/env bash
# Fills in the winget, Homebrew and Flatpak templates for one release.
#
# Usage: packaging/render-manifests.sh <version> <folder with the release downloads> <output folder>
# The downloads folder must hold the Windows installer, the macOS .dmg and the Linux .tar.gz.
set -euo pipefail

version="$1"
assets="$2"
out="$3"
here="$(cd "$(dirname "$0")" && pwd)"

sha() {
  local file="$assets/$1"
  if [ ! -f "$file" ]; then
    echo "missing release download: $1" >&2
    exit 1
  fi
  sha256sum "$file" | cut -d' ' -f1
}

setup_sha="$(sha "Wally-Setup-$version-x86_64.exe")"
dmg_sha="$(sha "Wally-$version-macos-universal.dmg")"
tar_sha="$(sha "wally-linux-x86_64.tar.gz")"

render() {
  sed -e '/^# Template/d' \
      -e "s/__VERSION__/$version/g" \
      -e "s/__SHA256_SETUP__/$setup_sha/g" \
      -e "s/__SHA256_DMG__/$dmg_sha/g" \
      -e "s/__SHA256_TAR__/$tar_sha/g" \
      "$1" > "$2"
  if grep -q '__[A-Z0-9_]*__' "$2"; then
    echo "unfilled placeholder left in $2" >&2
    exit 1
  fi
}

winget="$out/winget/manifests/s/SwamiMishra/Wally/$version"
mkdir -p "$winget" "$out/homebrew/Casks" "$out/flatpak"
for file in "$here"/winget/*.yaml; do
  render "$file" "$winget/$(basename "$file")"
done
render "$here/homebrew/wally.rb" "$out/homebrew/Casks/wally.rb"
render "$here/flatpak/io.github.swamimishra.Wally.yml" "$out/flatpak/io.github.swamimishra.Wally.yml"
render "$here/flatpak/io.github.swamimishra.Wally.metainfo.xml" "$out/flatpak/io.github.swamimishra.Wally.metainfo.xml"
echo "Install manifests for $version written to $out"

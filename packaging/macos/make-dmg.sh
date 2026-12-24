#!/usr/bin/env bash
# Packs an already built (and signed) Hako.app into a drag-to-install disk image: the app next
# to a link to /Applications. `rune bundle --format dmg` only puts the app itself in the image.
#
# Usage: packaging/macos/make-dmg.sh [APP] [OUT]
#   APP defaults to target/bundle/Hako.app (from `rune bundle --format app`)
#   OUT defaults to target/bundle/hako-macos-<arch>.dmg
set -euo pipefail

cd "$(dirname "$0")/../.."

app="${1:-target/bundle/Hako.app}"
out="${2:-target/bundle/hako-macos-$(uname -m | sed 's/arm64/aarch64/').dmg}"
name="$(basename "$app" .app)"

[ -d "$app" ] || { echo "no app bundle at $app" >&2; exit 1; }

stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT

ditto "$app" "$stage/$name.app"
ln -s /Applications "$stage/Applications"

rm -f "$out"
hdiutil create -volname "$name" -srcfolder "$stage" -ov -format UDZO "$out" >/dev/null
echo "wrote $out"

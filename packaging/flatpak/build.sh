#!/usr/bin/env bash
# Builds the Hako Flatpak bundle for the host architecture.
#
# Usage: packaging/flatpak/build.sh [VERSION]
# Needs: cargo (rustup), flatpak, flatpak-builder and the Flathub remote (added if missing).
# Output: target/bundle/hako-linux-<arch>.flatpak
set -euo pipefail

APP_ID=de.zekro.hako
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
arch="$(uname -m)"
version="${1:-$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -1)}"

cd "$root"
cargo build --release -p hako-app
install -m755 target/release/hako "$here/hako"

# Stamp the release into a copy of the metainfo, so the checked-in file stays untouched.
work="$root/target/flatpak"
mkdir -p "$work" target/bundle
cp "$here"/*.yml "$here"/*.desktop "$here/hako" "$work/"
sed "s|<!-- RELEASES -->|<release version=\"$version\" date=\"$(date -u +%F)\" />|" \
    "$here/$APP_ID.metainfo.xml" >"$work/$APP_ID.metainfo.xml"
# target/flatpak sits at the same depth as packaging/flatpak, so the manifest's ../../assets
# paths still resolve.

flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
flatpak-builder --user --force-clean --install-deps-from=flathub \
    --repo="$work/repo" --state-dir="$work/.flatpak-builder" \
    "$work/build" "$work/$APP_ID.yml"
flatpak build-bundle "$work/repo" "target/bundle/hako-linux-$arch.flatpak" "$APP_ID" \
    --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo
rm -f "$here/hako"
echo "wrote target/bundle/hako-linux-$arch.flatpak"

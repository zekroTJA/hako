#!/usr/bin/env bash
# Builds the Hako Flatpak bundle for the host architecture.
#
# Usage: packaging/flatpak/build.sh [VERSION]
# Needs: rustup, flatpak, flatpak-builder and the Flathub remote (added if missing).
# Output: target/bundle/hako-linux-<arch>.flatpak
#
# The binary is built inside the runtime's SDK (org.freedesktop.Sdk), with the host's rustup
# toolchain mounted in, so it links against the glibc the Flatpak runs with. Built on the host,
# it would need the host's glibc, and fail to start on a distribution newer than the runtime
# ("GLIBC_2.xx not found").
set -euo pipefail

APP_ID=de.zekro.hako
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
arch="$(uname -m)"
version="${1:-$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -1)}"
runtime_version="$(sed -n 's/^runtime-version: *"\(.*\)"/\1/p' "$here/$APP_ID.yml")"
sdk="org.freedesktop.Sdk//$runtime_version"
# The SDK has no clang, which bindgen needs to build llama.cpp's bindings (libclang, and the
# executable to find clang's own headers). When raising the
# runtime version, pick an LLVM that Flathub has for it.
llvm=llvm21
llvm_ext="org.freedesktop.Sdk.Extension.$llvm//$runtime_version"
cargo_home="${CARGO_HOME:-$HOME/.cargo}"
rustup_home="${RUSTUP_HOME:-$HOME/.rustup}"
# Apart from the host's target/: build scripts built there link against the host's glibc too.
target_dir="$root/target/flatpak/cargo"

cd "$root"
flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
flatpak install --user --noninteractive --or-update flathub "$sdk" "$llvm_ext"

mkdir -p "$target_dir"
flatpak run --share=network \
    --filesystem="$root" --filesystem="$cargo_home" --filesystem="$rustup_home" \
    --env=CARGO_HOME="$cargo_home" --env=RUSTUP_HOME="$rustup_home" \
    --env=CARGO_TARGET_DIR="$target_dir" \
    --env=LIBCLANG_PATH="/usr/lib/sdk/$llvm/lib" --env=CLANG_PATH="/usr/lib/sdk/$llvm/bin/clang" \
    --command=bash "$sdk" \
    -c 'cd "$1" && exec "$2/bin/cargo" build --release -p hako-app' _ "$root" "$cargo_home"
install -m755 "$target_dir/release/hako" "$here/hako"

# Stamp the release into a copy of the metainfo, so the checked-in file stays untouched.
work="$root/target/flatpak"
mkdir -p "$work" target/bundle
cp "$here"/*.yml "$here"/*.desktop "$here/hako" "$work/"
sed "s|<!-- RELEASES -->|<release version=\"$version\" date=\"$(date -u +%F)\" />|" \
    "$here/$APP_ID.metainfo.xml" >"$work/$APP_ID.metainfo.xml"
# target/flatpak sits at the same depth as packaging/flatpak, so the manifest's ../../assets
# paths still resolve.

flatpak-builder --user --force-clean --install-deps-from=flathub \
    --repo="$work/repo" --state-dir="$work/.flatpak-builder" \
    "$work/build" "$work/$APP_ID.yml"
flatpak build-bundle "$work/repo" "target/bundle/hako-linux-$arch.flatpak" "$APP_ID" \
    --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo
rm -f "$here/hako"
echo "wrote target/bundle/hako-linux-$arch.flatpak"

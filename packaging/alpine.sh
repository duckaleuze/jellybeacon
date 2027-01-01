#!/bin/sh
# Build the download for Alpine Linux and its checksum into target/alpine. Run it on
# Alpine, which has another C library (musl) than most distributions. Everything else
# uses appimage.sh.
set -eu
cd "$(dirname "$0")/.."
[ -e /etc/alpine-release ] || { echo "This only works on Alpine Linux." >&2; exit 1; }

out=target/alpine
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
name=Jellybeacon-$version-x86_64-musl

rm -rf "$out"
mkdir -p "$out/$name"
cargo build --locked --release
cp target/release/jellybeacon assets/jellybeacon.desktop LICENSE NOTICE "$out/$name/"
cp assets/icon.png "$out/$name/jellybeacon.png"
python3 packaging/licenses.py > "$out/$name/THIRD-PARTY-LICENSES"

tar -czf "$out/$name.tar.gz" -C "$out" "$name"
cd "$out"
sha256sum "$name.tar.gz" | tee "$name.tar.gz.sha256"

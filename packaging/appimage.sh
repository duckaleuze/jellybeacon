#!/usr/bin/env bash
# Build the AppImage and its checksum into target/appimage.
set -euo pipefail
cd "$(dirname "$0")/.."

out=target/appimage
dir=$out/AppDir
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
name=Jellybeacon-$version-x86_64.AppImage

fetch() {
    curl --fail --silent --show-error --location --proto '=https' -o "$out/$1" "$2"
    echo "$3  $out/$1" | sha256sum --check --quiet
}

rm -rf "$out"
mkdir -p "$dir"
cargo build --locked --release

github=https://github.com/AppImage
fetch appimagetool $github/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage \
    ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
fetch runtime $github/type2-runtime/releases/download/20251108/runtime-x86_64 \
    2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
chmod +x "$out/appimagetool"

install -Dm755 target/release/jellybeacon -t "$dir/usr/bin"
install -Dm644 assets/jellybeacon.desktop -t "$dir/usr/share/applications"
install -Dm644 assets/icon.png "$dir/usr/share/icons/hicolor/256x256/apps/jellybeacon.png"
install -Dm644 LICENSE NOTICE -t "$dir/usr/share/doc/jellybeacon"
python3 packaging/licenses.py > "$dir/usr/share/doc/jellybeacon/THIRD-PARTY-LICENSES"
ln -s usr/bin/jellybeacon "$dir/AppRun"
ln -s usr/share/applications/jellybeacon.desktop "$dir/jellybeacon.desktop"
ln -s usr/share/icons/hicolor/256x256/apps/jellybeacon.png "$dir/jellybeacon.png"
ln -s jellybeacon.png "$dir/.DirIcon"

ARCH=x86_64 "$out/appimagetool" --appimage-extract-and-run --no-appstream \
    --runtime-file "$out/runtime" "$dir" "$out/$name"
cd "$out"
sha256sum "$name" | tee "$name.sha256"

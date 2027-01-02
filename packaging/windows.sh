#!/bin/sh
# Build Jellybeacon-VERSION-windows-ARCH.zip and its checksum into target/windows. Run it
# on Windows in Git Bash, with Rust, Visual Studio's C++ tools and Python. ARCH is this
# computer's architecture.
set -eu
cd "$(dirname "$0")/.."

target=$(rustc -vV | tr -d '\r' | sed -n 's/^host: //p')
case $target in
x86_64-pc-windows-*) arch=x86_64 ;;
aarch64-pc-windows-*) arch=arm64 ;;
*) echo "This only works on Windows." >&2; exit 1 ;;
esac

out=target/windows
version=$(tr -d '\r' < Cargo.toml | sed -n 's/^version = "\(.*\)"/\1/p' | head -n 1)
name=Jellybeacon-$version-windows-$arch
dir=$out/$name

rm -rf "$out"
mkdir -p "$dir"
cargo build --locked --release
cp target/release/jellybeacon.exe "$dir/"
cp LICENSE "$dir/LICENSE.txt"
cp NOTICE "$dir/NOTICE.txt"
PYTHONUTF8=1 python packaging/licenses.py "$target" > "$dir/THIRD-PARTY-LICENSES.txt"
cat > "$dir/README.txt" <<EOF
Jellybeacon $version for Windows

Extract this folder to where you want to keep it, then open jellybeacon.exe. It runs in the
background, with an icon next to the clock. Click the icon to open the settings again. If
you don't see it there, click the arrow (^) first.

To update, quit Jellybeacon from its icon and replace this folder with the new one. Your
settings are kept.
To uninstall, turn off "Open Jellybeacon when I log in" in Settings, quit it, and delete
this folder and %APPDATA%\\jellybeacon.

Problems and source code: https://github.com/duckaleuze/jellybeacon
EOF

# Windows' own tar, which can write zip files.
tar="$(cygpath -u "$SYSTEMROOT")/System32/tar.exe"
"$tar" -a -cf "$out/$name.zip" -C "$out" "$name"
cd "$out"
sha256sum "$name.zip" | sed 's/ \*/  /' | tee "$name.zip.sha256"

#!/bin/sh
# Build Jellybeacon-VERSION-macos-arm64.zip, with the app inside, and its checksum into
# target/macos. Run it on a Mac with Apple silicon, with Rust, Xcode's tools and Python.
set -eu
cd "$(dirname "$0")/.."

[ "$(uname -sm)" = "Darwin arm64" ] || { echo "This only works on Macs with Apple silicon." >&2; exit 1; }
export MACOSX_DEPLOYMENT_TARGET=12.0

out=target/macos
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
name=Jellybeacon-$version-macos-arm64
dir=$out/$name
app=$dir/Jellybeacon.app

rm -rf "$out"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cargo build --locked --release
cp target/release/jellybeacon "$app/Contents/MacOS/"
cp assets/jellybeacon.icns "$app/Contents/Resources/"
cp LICENSE "$app/Contents/Resources/LICENSE.txt"
cp NOTICE "$app/Contents/Resources/NOTICE.txt"
python3 packaging/licenses.py aarch64-apple-darwin > "$app/Contents/Resources/THIRD-PARTY-LICENSES.txt"
# LSUIElement: it lives in the menu bar, and not in the Dock.
cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Jellybeacon</string>
    <key>CFBundleDisplayName</key><string>Jellybeacon</string>
    <key>CFBundleIdentifier</key><string>io.github.duckaleuze.jellybeacon</string>
    <key>CFBundleExecutable</key><string>jellybeacon</string>
    <key>CFBundleIconFile</key><string>jellybeacon</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.utilities</string>
    <key>LSUIElement</key><true/>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSLocalNetworkUsageDescription</key>
    <string>Jellybeacon connects to your Jellyfin server, which may be on your network.</string>
</dict>
</plist>
EOF
plutil -lint "$app/Contents/Info.plist"

# Apple silicon only runs signed programs. This signature says nothing about who made it.
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"

cat > "$dir/READ ME FIRST.txt" <<EOF
Jellybeacon $version for Macs with Apple silicon (macOS 12 or newer)

1. Move Jellybeacon to your Applications folder and open it.
2. macOS will say that it can't verify Jellybeacon, because the app isn't registered with
   Apple. Open System Settings > Privacy & Security, scroll down and choose Open Anyway.
   You only have to do this once per version. (Before macOS 15: right-click the app and
   choose Open.)
3. If macOS asks whether Jellybeacon may find devices on your local network, choose Allow.
   Otherwise it can't reach a Jellyfin server at home.

It runs in the background, with an icon in the menu bar. Open the app again to see its
settings.

To uninstall, turn off "Open Jellybeacon when I log in" in Settings, quit it, and delete
the app and ~/Library/Application Support/jellybeacon.

Problems and source code: https://github.com/duckaleuze/jellybeacon
EOF

ditto -c -k --norsrc --keepParent "$dir" "$out/$name.zip"
cd "$out"
shasum -a 256 "$name.zip" | tee "$name.zip.sha256"

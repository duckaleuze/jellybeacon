#!/bin/sh
# Install Jellybeacon under /usr/local, or update it to the latest release:
#
#   curl -fsSL https://raw.githubusercontent.com/duckaleuze/jellybeacon/main/install.sh | sh
#
#   ... | sh -s -- --remove    uninstall
#   ./install.sh --build       build from this source code instead of downloading
set -eu

releases=https://github.com/duckaleuze/jellybeacon/releases
bin=/usr/local/bin/jellybeacon
desktop=/usr/local/share/applications/jellybeacon.desktop
icons=/usr/local/share/icons/hicolor
icon=$icons/256x256/apps/jellybeacon.png

fail() {
    echo "$1" >&2
    exit 1
}

root() {
    if [ "$(id -u)" = 0 ]; then "$@"
    elif command -v sudo >/dev/null; then sudo "$@"
    else doas "$@"; fi
}

# The version of an installed or downloaded program, if it is Jellybeacon.
version() {
    "$1" --version 2>/dev/null | sed -n 's/^jellybeacon //p'
}

refresh() {
    root gtk-update-icon-cache -qtf "$icons" 2>/dev/null </dev/null || true
    # Otherwise, a running KDE Plasma does not notice new icons.
    dbus-send --session --type=signal /KIconLoader org.kde.KIconLoader.iconChanged int32:0 \
        2>/dev/null || true
}

remove() {
    for f in "$bin" "$desktop" "$icon"; do
        if [ -e "$f" ]; then root rm -f "$f" </dev/null; fi
    done
    refresh
    echo "Removed. If it is open, quit it from the tray icon."
    echo "Your settings are still in ~/.config/jellybeacon"
}

# Leaves the files to install in $from.
download() {
    arch=$(uname -m)
    [ "$arch" = x86_64 ] ||
        fail "There is no download for $arch. Get the source code and run ./install.sh --build"
    libc=$(getconf GNU_LIBC_VERSION 2>/dev/null | cut -d' ' -f2) || true
    musl=
    if [ -z "$libc" ] && [ -e "/lib/ld-musl-$arch.so.1" ]; then
        musl=-musl # Alpine Linux, which has its own download.
    elif [ -z "$libc" ] || [ "$(printf '%s\n' 2.35 "$libc" | sort -V | head -n 1)" != 2.35 ]; then
        fail "The download needs glibc 2.35 or newer (distributions from 2022 on). This system has ${libc:-another C library}.
Get the source code and run ./install.sh --build"
    fi

    new=$(curl -fsSLI -o /dev/null -w '%{url_effective}' "$releases/latest" | sed -n 's|.*/v||p')
    [ -n "$new" ] || fail "Could not find the latest version."
    if [ "$old" = "$new" ]; then
        echo "Jellybeacon $old is already the latest version."
        exit
    fi

    name="Jellybeacon-$new-$arch$musl"
    echo "Downloading Jellybeacon $new..."
    cd "$tmp"
    curl -fsSLO "$releases/download/v$new/$name.tar.gz"
    curl -fsSLO "$releases/download/v$new/$name.tar.gz.sha256"
    sha256sum -c "$name.tar.gz.sha256" >/dev/null || fail "The download is damaged. Please try again."
    tar -xzf "$name.tar.gz"
    from="$tmp/$name"
}

build() {
    cd "$(dirname "$0")"
    [ -f Cargo.toml ] || fail "--build only works from the source code."
    cargo build --release --locked
    cp "${CARGO_TARGET_DIR:-target}/release/jellybeacon" assets/jellybeacon.desktop "$tmp/"
    cp assets/icon.png "$tmp/jellybeacon.png"
    from=$tmp
}

# Everything is in functions, so nothing runs if only part of this arrives.
main() {
    case ${1:-} in
    "" | --build | --remove) ;;
    *) fail "Unknown option: $1. There are --build and --remove." ;;
    esac
    [ "$(id -u)" = 0 ] || command -v sudo >/dev/null || command -v doas >/dev/null || fail "This needs sudo or doas."
    old=
    if [ -e "$bin" ]; then
        old=$(version "$bin")
        [ -n "$old" ] || fail "$bin belongs to another program. Nothing was changed."
    fi
    if [ "${1:-}" = --remove ]; then
        remove
        exit
    fi
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    if [ "${1:-}" = --build ]; then build; else download; fi
    new=$(version "$from/jellybeacon")
    if [ -n "${musl:-}" ] && [ -z "$new" ]; then
        fail "Nothing was installed, because Jellybeacon needs a few libraries first. To get them:

    doas apk add libgcc"
    fi
    [ -n "$new" ] || fail "Jellybeacon does not run on this system. Nothing was installed."

    root install -Dm755 "$from/jellybeacon" "$bin" </dev/null ||
        fail "Could not write to /usr/local. If this system is read-only, use the AppImage: $releases/latest"
    root install -Dm644 "$from/jellybeacon.desktop" "$desktop" </dev/null
    root install -Dm644 "$from/jellybeacon.png" "$icon" </dev/null
    refresh

    if [ -n "$old" ] && [ "$old" != "$new" ]; then
        echo "Updated Jellybeacon from $old to $new. If it is open, quit it from the tray icon and open it again."
    else
        echo "Installed Jellybeacon $new. Start it from the menu or run: jellybeacon"
    fi
}

main "$@"

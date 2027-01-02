# Install Jellybeacon

[Back to Jellybeacon](../README.md)

| | Best for |
| --- | --- |
| [1. Install script](#1-install-script-recommended) | Most people. Installs and updates with one command. |
| [2. AppImage](#2-appimage) | Read-only systems such as SteamOS, or trying it without installing. |
| [3. Binary](#3-binary) | Putting the program where you want it. |
| [Build](build.md) | Compiling it yourself. |

The downloads are for normal 64-bit PCs (`x86_64`, Intel and AMD) with a distribution from 2022
or later (glibc 2.35), or [Alpine Linux](#alpine-linux). Wayland and X11 both work.

## 1. Install script (recommended)

    curl -fsSL https://raw.githubusercontent.com/duckaleuze/jellybeacon/main/install.sh | sh

It downloads the latest release, checks it and installs it to `/usr/local`, so it asks for
your password. **To update, run the same command again.** To uninstall:

    curl -fsSL https://raw.githubusercontent.com/duckaleuze/jellybeacon/main/install.sh | sh -s -- --remove

## 2. AppImage

Get it from the [latest release](https://github.com/duckaleuze/jellybeacon/releases/latest),
make it executable and run it. It [uses more memory](memory.md) than the others. Not for Alpine Linux.

## 3. Binary

Get `Jellybeacon-*.tar.gz` from the [latest release](https://github.com/duckaleuze/jellybeacon/releases/latest),
unpack it and run `jellybeacon`.

## Alpine Linux

Alpine has its own build, because it uses musl instead of glibc. The install script picks the
right one; it needs `curl` and `libgcc` (`doas apk add curl libgcc`). If you download the binary
yourself, take the one ending in `-musl`.

## Checking a download

GitHub builds and signs the releases from the code here ([how](../.github/workflows/release.yml)).
To check a file you downloaded:

    gh attestation verify FILE --repo duckaleuze/jellybeacon

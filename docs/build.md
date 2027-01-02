# Build Jellybeacon

[Back to Jellybeacon](../README.md)

Building needs Rust 1.95 or newer and a C compiler:

| | |
| --- | --- |
| Arch, CachyOS | `sudo pacman -S --needed git base-devel rust` |
| Debian 13, Ubuntu 24.04 | `sudo apt install git gcc libc6-dev rustup && rustup default stable` |
| Fedora | `sudo dnf install git gcc cargo` |
| Alpine Linux 3.25 | `doas apk add git build-base cargo` |

Then get the source code:

    git clone https://github.com/duckaleuze/jellybeacon
    cd jellybeacon

And in it:

    cargo run --release      try it without installing
    ./install.sh --build     build it and install that
    packaging/appimage.sh    make an AppImage (also needs curl and Python)

## Windows and Mac

Both need [Rust](https://rustup.rs). Windows also needs the C++ build tools from
[Visual Studio](https://visualstudio.microsoft.com/downloads/), and a Mac needs Apple's tools
(`xcode-select --install`). If it stops on Windows because NASM is missing, set
`AWS_LC_SYS_PREBUILT_NASM` to `1`.

    cargo run --release      try it
    packaging/windows.sh     make the zip file, in Git Bash (also needs Python)
    packaging/macos.sh       make the zip file, with the app inside

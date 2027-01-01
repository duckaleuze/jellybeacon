<img src="assets/icon.png" alt="" width="128">

# Jellybeacon

Shows what you are watching or listening to on [Jellyfin](https://jellyfin.org/)
in your Discord status. For Linux.

* Movies, shows, music and live TV, with posters and album covers.
* Runs in the background with a tray icon, using [little memory](#memory-use).
* Signs in with Quick Connect or an API key.
* Can hide chosen libraries, tags and kinds of media.

**[Install](#install)** · **[Build](#build)** · **[Usage](#usage)** · **[Settings](#settings)** ·
**[Memory use](#memory-use)** · **[Privacy](#privacy)** · **[License](#license)** ·
**[Changelog](CHANGELOG.md)**

## Install

| | Best for |
| --- | --- |
| [1. Install script](#1-install-script-recommended) | Most people. Installs and updates with one command. |
| [2. AppImage](#2-appimage) | Read-only systems such as SteamOS, or trying it without installing. |
| [3. Binary](#3-binary) | Putting the program where you want it. |
| [Build](#build) | Compiling it yourself. |

The downloads are for normal 64-bit PCs (`x86_64`, Intel and AMD) with a distribution from 2022
or later (glibc 2.35), or [Alpine Linux](#alpine-linux). Wayland and X11 both work.

### 1. Install script (recommended)

    curl -fsSL https://raw.githubusercontent.com/duckaleuze/jellybeacon/main/install.sh | sh

It downloads the latest release, checks it and installs it to `/usr/local`, so it asks for
your password. **To update, run the same command again.** To uninstall:

    curl -fsSL https://raw.githubusercontent.com/duckaleuze/jellybeacon/main/install.sh | sh -s -- --remove

### 2. AppImage

Get it from the [latest release](https://github.com/duckaleuze/jellybeacon/releases/latest),
make it executable and run it. It [uses more memory](#memory-use) than the others. Not for Alpine Linux.

### 3. Binary

Get `Jellybeacon-*.tar.gz` from the [latest release](https://github.com/duckaleuze/jellybeacon/releases/latest),
unpack it and run `jellybeacon`.

### Alpine Linux

Alpine has its own build, because it uses musl instead of glibc. The install script picks the
right one; it needs `curl` and `libgcc` (`doas apk add curl libgcc`). If you download the binary
yourself, take the one ending in `-musl`.

### Checking a download

GitHub builds and signs the releases from the code here ([how](.github/workflows/release.yml)).
To check a file you downloaded:

    gh attestation verify FILE --repo duckaleuze/jellybeacon

## Build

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

## Usage

1. Open Jellybeacon from your application launcher.
2. Enter the address of your Jellyfin server.
3. Click **Connect**. Leave the API key and username blank to sign in with Quick Connect.

It then keeps running in the background. Click the tray icon or open it again to show the
settings window.

### Without a desktop

For servers and similar, run `jellybeacon --headless`. See `jellybeacon --help` for more options.

## Settings

Everything in the settings window has a tooltip.

### Files

Both are in `~/.config/jellybeacon` and can only be read by you, as they contain API keys and
your viewing history.

| File | Contents |
| --- | --- |
| `jellybeacon.ini` | Settings |
| `jellybeacon.log` | Log |

### Advanced settings

These are only in `jellybeacon.ini`:

| Setting | Default | Description |
| --- | --- | --- |
| `MEDIA_TYPES` | `Movies,Shows,Music,LiveTV` | What to show. If several are playing, the first in this list is shown. |
| `SESSION_TIMEOUT` | `2` | Seconds without playback before the status is cleared. |
| `STALE_GRACE_PERIOD` | `5` | Seconds after the expected end before the status is cleared. |
| `LOG_LEVEL_FILE` | `DEBUG` | How much to write to the log file. |
| `LOG_MAX_BYTES` | `5242880` | Size at which a new log file is started. |
| `LOG_MAX_FILES` | `3` | How many old log files to keep. |
| `DISCORD_CLIENT_ID` | | The Discord application to use, which provides the name and the images in `assets/discord`. |
| `JELLYFIN_DEVICE_ID` | | The device ID to use instead of a generated one. |

## Memory use

![Memory in megabytes. Installed: 8 in the background, 43 with the settings window open and 9 after closing it. AppImage: 21, 59 and 25.](assets/memory.svg)

The settings window is a separate process, so its memory is given back when you close it.

<details>
<summary>How this was measured</summary>

With version 0.2.2 on KDE's window manager (KWin 6.8.4) and an AMD graphics card, in January 2027,
while an episode was playing on a test server. The numbers are the middle value of three runs, with
all processes of Jellybeacon included. They are the proportional set size (PSS), in which memory
shared with other programs is divided among them. They vary a little between systems, and for the
AppImage also between runs.

</details>

## Privacy

Jellybeacon contacts:

* Your Jellyfin server.
* [TMDB](https://www.themoviedb.org/), if you enter an API key for it.
* [MusicBrainz](https://musicbrainz.org/) and the
  [Cover Art Archive](https://coverartarchive.org/), for music. They receive the
  artist and album if Jellyfin has no MusicBrainz ID. This search can be turned off.

Discord loads images from the links it is given. These can be on your Jellyfin
server, if it uses HTTPS, and with poster padding they go through
[wsrv.nl](https://wsrv.nl/).

## License

[GNU General Public License, version 3](LICENSE). Parts come from software under the
MIT License, see [NOTICE](NOTICE).

### Credits

The code was written by an AI (Claude) at the direction of duckaleuze.

The logo was made by duckaleuze. It is based on the
[Jellyfin logo](https://github.com/jellyfin/jellyfin-ux) by the Jellyfin contributors
and the Discord logo. The images in `assets/discord` show the Jellyfin logo on a dark
background. The Jellyfin logo and these adaptations of it are under
[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). Logos and names are
trademarks of their owners.

Not affiliated with or endorsed by Jellyfin or Discord. This product uses the
TMDB API but is not endorsed or certified by TMDB.

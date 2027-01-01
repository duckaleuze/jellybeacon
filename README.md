<img src="assets/icon.png" alt="" width="128">

# Jellybeacon

Shows what you are watching or listening to on [Jellyfin](https://jellyfin.org/)
in your Discord status. For Linux.

* Movies, shows, music and live TV, with posters and album covers.
* Runs in the background with a tray icon, using little memory.
* Signs in with Quick Connect or an API key.
* Can hide chosen libraries, tags and kinds of media.

## Memory use

![Memory use over time: about 8 MB in the background, about 41 MB in total while the settings window is open, and about 8 MB again after closing it](assets/memory.svg)

The settings window is a separate process, so its memory is given back when you
close it. This was measured over 90 seconds with version 0.1.0 on KDE Plasma, while
an episode was playing on a test server. It is the proportional set size (PSS), in
which memory shared with other programs is divided among them. It varies a little
between systems, and the AppImage uses about 13 MB more.

## Install

### 1. Install script (recommended)

    curl -fsSL https://raw.githubusercontent.com/duckaleuze/jellybeacon/main/install.sh | sh

It downloads the latest release, checks it and installs it to `/usr/local`, so it asks for
your password. **To update, run the same command again.** To uninstall:

    curl -fsSL https://raw.githubusercontent.com/duckaleuze/jellybeacon/main/install.sh | sh -s -- --remove

### 2. AppImage

Nothing to install, so it is also the one for read-only systems such as SteamOS. Get it from the
[latest release](https://github.com/duckaleuze/jellybeacon/releases/latest), make it executable and run it.
It uses about 13 MB more memory, because another process keeps the AppImage open.
Not for Alpine Linux.

### 3. Binary

Get `Jellybeacon-*.tar.gz` from the [latest release](https://github.com/duckaleuze/jellybeacon/releases/latest),
unpack it and run `jellybeacon`. On Alpine Linux, take the one ending in `-musl`.

### Requirements

The downloads are for normal 64-bit PCs (`x86_64`, Intel and AMD) with a distribution from 2022
or later (glibc 2.35). Wayland and X11 both work.

**Alpine Linux** has its own build, because it uses musl instead of glibc. The install script picks
the right one; it needs `curl` and `libgcc` (`doas apk add curl libgcc`).

GitHub builds and signs the releases from the code here ([how](.github/workflows/release.yml)).
To check a file you downloaded: `gh attestation verify FILE --repo duckaleuze/jellybeacon`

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

Open Jellybeacon from your application launcher, enter the address of your Jellyfin
server and click Connect. Leave the API key and username blank to sign in with Quick
Connect.

Click the tray icon or open it again to show the settings window. For servers and
other uses without a desktop, run `jellybeacon --headless`. See `jellybeacon --help`
for more options.

## Settings

Everything in the settings window has a tooltip. Settings are stored in
`~/.config/jellybeacon/jellybeacon.ini`, next to the log, `jellybeacon.log`. Both can
only be read by you, as they contain API keys and your viewing history.

A few settings are only in the file:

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

## Services it contacts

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

The code was written by an AI (Claude) at the direction of duckaleuze.

The logo was made by duckaleuze. It is based on the
[Jellyfin logo](https://github.com/jellyfin/jellyfin-ux) by the Jellyfin contributors
and the Discord logo. The images in `assets/discord` show the Jellyfin logo on a dark
background. The Jellyfin logo and these adaptations of it are under
[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). Logos and names are
trademarks of their owners.

Not affiliated with or endorsed by Jellyfin or Discord. This product uses the
TMDB API but is not endorsed or certified by TMDB.

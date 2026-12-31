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
between systems.

## Installation

Download the AppImage and its `.sha256` file from the
[latest release](https://github.com/duckaleuze/jellybeacon/releases/latest), for 64-bit
x86 systems with glibc 2.35 or later. Check it, make it executable and open it:

```
sha256sum --check Jellybeacon-*.sha256
chmod +x Jellybeacon-*.AppImage
./Jellybeacon-*.AppImage
```

### From source

Needs Rust 1.95 or later and a C compiler.

```
cargo build --locked --release
install -Dm755 target/release/jellybeacon -t ~/.local/bin
install -Dm644 assets/icon.png ~/.local/share/icons/hicolor/256x256/apps/jellybeacon.png
install -Dm644 assets/jellybeacon.desktop -t ~/.local/share/applications
```

KDE Plasma may not notice the new icon until you log in again. To refresh it now:

```
dbus-send --session --type=signal /KIconLoader org.kde.KIconLoader.iconChanged int32:0
```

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

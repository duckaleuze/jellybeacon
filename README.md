<div align="center">

<img src="assets/icon-papirus.svg" width="128" alt="">

# Jellybeacon

**Shows what you're watching or listening to on Jellyfin in your Discord status. For Linux.**

<a href="#install"><img src="assets/button-install.svg" height="44" alt="Install"></a>&nbsp;
<a href="docs/install.md#2-appimage"><img src="assets/button-appimage.svg" height="44" alt="AppImage"></a>

<br>

<p><img src="assets/status.webp" alt="Three statuses: watching an episode of Caminandes, watching the film Sintel, and listening to I Move On. Each has a picture, a title and how far along it is."></p>

<sub>A drawing of how it looks in Discord, with [Blender's free films](docs/credits.md).</sub>

</div>

## What you get

- **Movies, shows, music and live TV,** with posters and album covers
- **Easy to set up:** sign in with Quick Connect or an API key
- **Out of your way:** it runs in the background, with a tray icon
- **Only what you want to show:** hide libraries, tags or kinds of media

<img src="assets/settings.webp" alt="The settings window, with the server, the kinds of media to show, posters and Discord options">

## Light on your computer

<img src="assets/memory-use.svg" alt="Memory: 8 MB in the background, 43 MB with the settings window open and 9 MB after closing it.">

Jellybeacon is written in Rust. [How it was measured](docs/memory.md)

## Install

```sh
curl -fsSL https://raw.githubusercontent.com/duckaleuze/jellybeacon/main/install.sh | sh
```

Run it again to update. There's also an [AppImage](docs/install.md#2-appimage) and a
[plain program](docs/install.md#3-binary), and [how to uninstall](docs/install.md#1-install-script-recommended).

Then open Jellybeacon, enter the address of your Jellyfin server and click **Connect**. That's all.

It works on normal 64-bit PCs with a distribution from 2022 or later, on Wayland and X11, and has its own build for
[Alpine Linux](docs/install.md#alpine-linux).

---

<div align="center">

[What's new](CHANGELOG.md) · [Settings](docs/settings.md) · [Privacy](docs/privacy.md) · [Build](docs/build.md) · [Credits](docs/credits.md) · [Report a problem](https://github.com/duckaleuze/jellybeacon/issues)

Made with the help of AI. Free software under the [GPL, version 3](LICENSE), with parts under the MIT License ([NOTICE](NOTICE)).<br>
Not affiliated with or endorsed by Jellyfin or Discord.

</div>

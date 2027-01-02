<div align="center">

<img src="assets/jellybeacon.svg" width="128" alt="">

# Jellybeacon

**Shows what you're watching or listening to on Jellyfin in your Discord status.**

<a href="#linux"><img src="assets/button-linux.svg" height="44" alt="Get it for Linux"></a>&nbsp;
<a href="#windows"><img src="assets/button-windows.svg" height="44" alt="Get it for Windows"></a>&nbsp;
<a href="#mac"><img src="assets/button-mac.svg" height="44" alt="Get it for Mac"></a>

<br>

<p><img src="assets/status.webp" alt="Three statuses: watching an episode of Caminandes, watching the film Sintel, and listening to I Move On. Each has a picture, a title and how far along it is."></p>

<sub>A drawing of how it looks in Discord, with [Blender's free films](docs/credits.md).</sub>

</div>

## What you get

- **Movies, shows, music and live TV,** with posters and album covers
- **Easy to set up:** sign in with Quick Connect or an API key
- **Out of your way:** it runs in the background, with a tray icon

<img src="assets/settings.webp" alt="The window, with the address of the server and a log of what was shown in Discord">

<table>
<tr>
<td width="50%" align="center"><img src="assets/filters.webp" alt="Switches for movies, shows, music and live TV, and buttons to choose libraries and tags"><br><b>Only what you want to show</b><br>Hide libraries, tags or kinds of media</td>
<td width="50%" align="center"><img src="assets/themes.webp" alt="The same window in a light theme"><br><b>Your colors</b><br>24 themes, and any accent color</td>
</tr>
</table>

## Light on your computer

<img src="assets/memory-use.svg" alt="Memory: 8 MB in the background, 44 MB with the settings window open and 8 MB after closing it.">

Jellybeacon is written in Rust. These numbers are from Linux. [How they were measured](docs/memory.md)

## Install

Install it for your system, open Jellybeacon, enter the address of your Jellyfin server and click **Connect**. That's all.

### Linux

```sh
curl -fsSL https://raw.githubusercontent.com/duckaleuze/jellybeacon/main/install.sh | sh
```

Run it again to update. There's also an [AppImage and a plain program](docs/install.md#other-ways).

### Windows

For Windows 10 or newer. Get the `windows` zip file from the [latest release](https://github.com/duckaleuze/jellybeacon/releases/latest), extract it and open
`jellybeacon.exe`. If Windows warns you, choose **More info**, then **Run anyway**.

### Mac

For Apple silicon (M1 or newer) and macOS 12 or newer, with [Homebrew](https://brew.sh):

```sh
brew install --cask duckaleuze/tap/jellybeacon
```

The app isn't notarized by Apple, so this removes macOS's download mark from it. There's also a
[zip file](docs/install.md#mac).

The Windows and Mac versions are new, so please
[say whether they work for you](https://github.com/duckaleuze/jellybeacon/issues).

---

<div align="center">

[What's new](CHANGELOG.md) · [Settings](docs/settings.md) · [Privacy](docs/privacy.md) · [Build](docs/build.md) · [Credits](docs/credits.md) · [Report a problem](https://github.com/duckaleuze/jellybeacon/issues)

Made with the help of AI. Free software under the [GPL, version 3](LICENSE), with parts under the MIT License ([NOTICE](NOTICE)).<br>
Not affiliated with or endorsed by Jellyfin or Discord.

</div>

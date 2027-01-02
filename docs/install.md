# Install Jellybeacon

[Back to Jellybeacon](../README.md)

**[Linux](#linux)** · **[Windows](#windows)** · **[Mac](#mac)** · **[Checking a download](#checking-a-download)**

The Windows and Mac versions are new. Please [say whether they work for you](https://github.com/duckaleuze/jellybeacon/issues),
even if everything is fine.

## Linux

    curl -fsSL https://raw.githubusercontent.com/duckaleuze/jellybeacon/main/install.sh | sh

It downloads the latest release, checks it and installs it to `/usr/local`, so it asks for
your password. **To update, run the same command again.** To uninstall:

    curl -fsSL https://raw.githubusercontent.com/duckaleuze/jellybeacon/main/install.sh | sh -s -- --remove

It works on normal 64-bit PCs (`x86_64`, Intel and AMD) with a distribution from 2022 or later
(glibc 2.35), on Wayland and X11.

### Other ways

Both are in the [latest release](https://github.com/duckaleuze/jellybeacon/releases/latest).

- **AppImage:** nothing to install, so it's also the one for read-only systems such as SteamOS. Make it
  executable and run it. It [uses more memory](memory.md) than the others. Not for Alpine Linux.
- **Binary:** unpack `Jellybeacon-*-x86_64.tar.gz` and run `jellybeacon`.

You can also [build it yourself](build.md).

### Alpine Linux

Alpine has its own build, because it uses musl instead of glibc. The install script picks the
right one; it needs `curl` and `libgcc` (`doas apk add curl libgcc`). If you download the binary
yourself, take the one ending in `-musl`.

## Windows

For Windows 10 or newer.

1. Get the `windows` zip file from the [latest release](https://github.com/duckaleuze/jellybeacon/releases/latest):
   `x86_64` for normal PCs, `arm64` for ARM ones, like those with a Snapdragon.
2. Right-click it, choose **Extract All** and pick the folder where you want to keep it.
3. Open `jellybeacon.exe` in the extracted folder.

Windows may say that it "protected your PC", because it doesn't know the program yet. Choose
**More info**, then **Run anyway**.

Jellybeacon runs in the background, with an icon next to the clock. If you don't see it, click the
arrow (^) there.

To update, quit Jellybeacon from its icon and replace the folder with the new one. To uninstall,
turn off **Open Jellybeacon when I log in** in Settings, quit it, and delete the folder and
`%APPDATA%\jellybeacon`.

## Mac

Only for Macs with Apple silicon (M1 or newer), with macOS 12 or newer.

With [Homebrew](https://brew.sh):

```sh
brew install --cask duckaleuze/tap/jellybeacon
```

Then open Jellybeacon from your Applications folder. It runs in the background, with an icon in the
menu bar. To update, run `brew upgrade --cask jellybeacon`.

> [!NOTE]
> Jellybeacon isn't notarized, which means that Apple hasn't checked it. So that it opens without a warning,
> [the Homebrew version](https://github.com/duckaleuze/homebrew-tap/blob/main/Casks/jellybeacon.rb) removes the
> `com.apple.quarantine` mark that macOS puts on downloaded apps. If you'd rather approve the app yourself,
> use the zip file.

Without Homebrew:

1. Get the `macos` zip file from the [latest release](https://github.com/duckaleuze/jellybeacon/releases/latest),
   open it and move Jellybeacon to your Applications folder.
2. Open it. macOS will say that it can't verify Jellybeacon, because the app isn't registered with Apple.
   Go to **System Settings > Privacy & Security**, scroll down and choose **Open Anyway**. You only have to
   do this once per version. Before macOS 15, right-click the app and choose **Open** instead.

To update, quit Jellybeacon and replace the app with the new one.

Either way, if macOS asks whether Jellybeacon may find devices on your local network, choose **Allow**.
Otherwise it can't reach a server at home.

## Checking a download

GitHub builds and signs the releases from the code here ([how](../.github/workflows/release.yml)).
To check a file you downloaded, on any system:

    gh attestation verify FILE --repo duckaleuze/jellybeacon

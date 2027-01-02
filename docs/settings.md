# Using Jellybeacon

[Back to Jellybeacon](../README.md)

1. Open Jellybeacon.
2. Enter the address of your Jellyfin server.
3. Click **Connect**. Leave the API key and username blank to sign in with Quick Connect.

It then keeps running in the background. Click the tray icon or open it again to show the
window. On a Mac, the icon is in the menu bar.

## Without a desktop

For servers and similar, run `jellybeacon --headless`. See `jellybeacon --help` for more options.

## Settings

### Files

Settings > Advanced has a button for the settings file, and **Connection** one for the log. Only you can read
them, as they contain API keys and your viewing history. They are here:

| System | Folder |
| --- | --- |
| Linux | `~/.config/jellybeacon` |
| Windows | `%APPDATA%\jellybeacon` |
| Mac | `~/Library/Application Support/jellybeacon` |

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

---
title: Guide
---

## Install

1. Download `glassbar.exe` from the [download page](/download/) or the latest GitHub release.
2. Move it somewhere permanent, for example `Documents\glassbar\glassbar.exe`. It is a single file with no installer and no dependencies.
3. Run it. The bar appears at the top of your main monitor and reserves its space, so maximised windows stop below it.
4. To start it with Windows, open Settings and turn on **Start with Windows** (*Iniciar con Windows*). This adds one entry under `HKCU\…\CurrentVersion\Run` and nothing else.

Windows SmartScreen may show a warning the first time because the .exe is not code-signed yet. Choose **More info → Run anyway**. The source is public and each release is built from it.

**Requirements:** Windows 11 x64. Windows 10 may work but is not tested.

### Uninstall

Right-click an empty part of the bar and choose **Quit**. If you enabled Start with Windows, turn it off first (or delete the `glassbar` value in the Run key). Delete `glassbar.exe`, and delete `%APPDATA%\glassbar` if you also want your settings gone.

### Coming from an older version

Up to v0.7.0 the app was called macbar. The first time Glassbar starts it copies your settings from `%APPDATA%\macbar` to `%APPDATA%\glassbar` and leaves the old folder untouched as a backup (delete it whenever you like). If the old version started with Windows, Glassbar replaces that entry with its own. Quit the old version before opening Glassbar: only one of them runs at a time.

## Settings

Open Settings in any of three ways: click Glassbar’s icon among the hidden tray icons, right-click an empty part of the bar and choose *Configuración…*, or search for `settings`.

| Section | What you can change |
|---|---|
| Bar | Top or bottom, solid bar, which icons appear (Bluetooth, weather…) |
| Island and card | Open on click or on hover, glance on an empty island, which notices to show |
| Desktop and widgets | Turn each widget on or off, size, design, floating or glass card, Arrange |
| Dock | On or off, auto-hide, pinned apps, light or dark glass |
| News and Stocks | Topics, country, language, your own feeds, muted words; tickers, chart period, refresh rate |
| Weather | City or exact coordinates (otherwise detected automatically) |
| Profiles and themes | Work, Leisure, Personal, accent colour, export or import a `.glassbartema` file |
| Start with Windows | Launch Glassbar when you sign in |

The interface follows your Windows language: Spanish or English.

### Config file

Some options also live in `%APPDATA%\glassbar\config.ini`:

```ini
; weather location (otherwise detected automatically)
ciudad = Madrid
; or exact coordinates
; lat = 40.42
; lon = -3.70
; a click on the island plays/pauses instead of opening the card
; tarjeta_clic = pausar
; open the card after hovering the island for a moment
; tarjeta_hover = si
```

Widget positions are saved in `widgets.ini` and Dock options in `dock.ini`, in the same folder.

### Profiles and accents

Pick one of eight accents: Blue, Violet, Pink, Orange, Green, Red, Graphite or your Windows accent colour. Profiles bundle accent, widgets and island options; export one as `.glassbartema` to share it or move it to another PC.

## Shortcuts

| Keys | Where | Action |
|---|---|---|
| `Win+Alt+W` | Anywhere | Switch desktop face (widgets ↔ icons) |
| `Space` | Island card | Play or pause |
| `←` / `→` | Island card | Back or forward 5 seconds |
| `↑` / `↓` | Island card | Volume up or down |
| `Esc` | Island card, panels | Close |
| `↑` / `↓` · `Enter` | Search | Move · open |
| `Ctrl+Enter` | Search | Open the file’s folder |
| Middle-click | Island | Play or pause |
| Horizontal swipe | Island | Next or previous track |
| Double-click | Empty desktop | Switch desktop face |

### Search commands

| Type | What it does |
|---|---|
| An app, file, folder or setting | Opens it (Start menu apps, Windows Search index, Settings pages) |
| `2*(3+4)` | Calculator, `Enter` copies the result |
| `10 km to mi`, `30 c to f` | Unit conversion |
| `5 min`, `timer 90s`, `1h 30m` | Starts a timer in the island |
| `yt cats`, `gh glassbar`, `w Madrid`, `maps cafe` | Searches that site |
| `:fire` | Emoji picker |
| `#ff8800`, `rgb(255,136,0)` | Colour preview |
| `left`, `right`, `max`, `center`, `min` | Snaps the window you were using |
| `uuid`, `password 24`, `b64 text`, `ip` | Developer tools, `Enter` copies |
| `lock`, `sleep`, `dark`, `mute`, `shot` | System commands |
| `caffeine`, `pomodoro`, `picker`, `note`, `present`, `settings` | Glassbar tools |

The clipboard history lives only in memory and skips passwords and anything a password manager marks as private.

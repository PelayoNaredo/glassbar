---
title: Guide
---

## Install

1. Download `glassbar.exe` from the [download page](/download/) or the latest GitHub release.
2. Move it somewhere permanent, for example `Documents\glassbar\glassbar.exe`. It is a single file with no installer and no dependencies.
3. Run it. The bar appears at the top of your main monitor and reserves its space, so maximised windows stop below it.
4. To start it with Windows, open Settings and turn on **Start with Windows** under General. This adds one entry under `HKCU\…\CurrentVersion\Run` and nothing else.

Windows SmartScreen may show a warning the first time because the .exe is not code-signed yet. Choose **More info → Run anyway**. The source is public and each release is built from it.

**Requirements:** Windows 11 x64. Windows 10 may work but is not tested.

### Uninstall

Right-click an empty part of the bar and choose **Quit**. If you enabled Start with Windows, turn it off first (or delete the `glassbar` value in the Run key). Delete `glassbar.exe`, and delete `%APPDATA%\glassbar` if you also want your settings gone.

### Coming from an older version

Up to v0.7.0 the app was called macbar. The first time Glassbar starts it copies your settings from `%APPDATA%\macbar` to `%APPDATA%\glassbar` and leaves the old folder untouched as a backup (delete it whenever you like). If the old version started with Windows, Glassbar replaces that entry with its own. Quit the old version before opening Glassbar: only one of them runs at a time.

## Settings

Open Settings in any of three ways: click Glassbar’s icon among the hidden tray icons, right-click an empty part of the bar and choose **Settings…**, or search for `settings`.

| Section | What you can change |
|---|---|
| General | Start with Windows, language, bar position (top or bottom), solid bar over maximised windows, the Bluetooth icon, accent colour, presentation mode, automatic brightness |
| Island and card | Open the card on click or on hover, the glance on an empty island, the high-CPU and Bluetooth notices |
| Desktop and widgets | Widgets on or off, widget layouts, Arrange, each widget with its size and design, floating or glass cards, text colour, the widgets and icons faces |
| Dock | On or off, Hide the Windows taskbar, style (Glass or Transparent), icon size, magnification, auto-hide, open apps, Recycle Bin |
| News | Topics, country, language, your own RSS and Atom feeds, muted words, hidden outlets |
| Stocks | Symbols, chart period, refresh rate, price alerts |
| Tools | Caffeine, Pomodoro, colour picker, quick note |
| Profiles and themes | Work, Leisure and Personal profiles; export or import a theme as a `.glassbartema` file |
| Weather | City or exact coordinates (otherwise detected automatically) |

The interface follows your Windows language, Spanish or English, or you can pick one under General. Light or dark follows Windows.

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

Widget positions are saved in `widgets.ini`, your widget layouts in `widgets_perfiles.ini` and Dock options in `dock.ini`, all in the same folder.

### Profiles, themes and accents

Pick one of eight accents: Blue, Violet, Pink, Orange, Green, Red, Graphite or Windows color. A **profile** (Work, Leisure or Personal) keeps its own copy of your settings and widgets, so you can switch between setups. A **theme** holds the look (accent, text colour and style); export it as a `.glassbartema` file to share it or move it to another PC.

**Widget layouts** are separate: they only change the widgets. Six come built in (Essentials, Productivity, Music, Information, Full dashboard and Minimal) and *Save current layout as a profile…* adds your own.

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

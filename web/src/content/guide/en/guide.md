---
title: Guide
---

## Install

1. Download `glassbar.exe` from the [download page](/download/) or the latest GitHub release.
2. Run it from wherever it landed. A welcome window offers **Install** or **Try without installing**, with **Open when Windows starts** on by default.
3. **Install** copies the same file to `%LOCALAPPDATA%\Programs\Glassbar`, adds a Start menu shortcut and an entry in **Settings → Apps → Installed apps**, and opens the installed copy. It is per user and needs no administrator rights. The downloaded file stays where it is; you can delete it.
4. The bar appears at the top of your main monitor and reserves its space, so maximised windows stop below it.

**Try without installing** runs it from where it is and doesn't ask again. You can install later from **Settings → About → Install Glassbar**.

**Updating:** run the newer `glassbar.exe`. The window offers **Update to vX.Y.Z**; Glassbar closes for a moment, the installed copy is replaced and it opens again with your settings. Running an older file never downgrades without telling you.

**Scripts:** `glassbar.exe --instalar --silencioso` installs (or updates) without a window; add `--sin-arranque` to skip the startup entry.

Windows SmartScreen may show a warning the first time because the .exe is not code-signed yet. Choose **More info → Run anyway**. The source is public and each release is built from it.

**Requirements:** Windows 11 x64. Windows 10 may work but is not tested.

### Uninstall

Open **Settings → Apps → Installed apps**, find Glassbar and choose **Uninstall**. Glassbar asks first and offers **Also delete my settings** (off by default, for `%APPDATA%\glassbar`). It quits the running bar, gives the Windows taskbar back if the Dock had hidden it, and removes the startup entry, the Start menu shortcut, the Installed apps entry and its folder. Silent: `"%LOCALAPPDATA%\Programs\Glassbar\glassbar.exe" --desinstalar --silencioso` (add `--borrar-ajustes` to delete settings too).

If you never installed it, quit it from the bar's menu, turn off Start with Windows and delete `glassbar.exe` (and `%APPDATA%\glassbar` for your settings).

### Coming from an older version

Up to v0.7.0 the app was called macbar. The first time Glassbar starts it copies your settings from `%APPDATA%\macbar` to `%APPDATA%\glassbar` and leaves the old folder untouched as a backup (delete it whenever you like). If the old version started with Windows, Glassbar replaces that entry with its own. Quit the old version before opening Glassbar: only one of them runs at a time.

If you already used a loose `glassbar.exe`, the first run of a version with the installer offers once to **Move into place**: your settings stay, and Start with Windows moves to the installed copy.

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

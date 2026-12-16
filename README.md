# Glassbar — macOS-style menu bar for Windows 11

**Glassbar** is a lightweight, native **macOS-style top menu bar for Windows 11**, written in **Rust** with **Win32 + Direct2D** (no Electron, no WebView). It adds a translucent top bar with app menus, a Dynamic Island–style pill, a **Dock** with magnification, a Control Center, Wi‑Fi and weather panels, a calendar, a system tray and its own Spotlight-like search, plus 22 animated **desktop widgets** rendered on the GPU. It works across several displays and uses almost no CPU when idle.

![Glassbar: macOS-like menu bar on Windows 11](docs/glassbar-menu-bar-windows-11.png)

<p align="center">
  <img src="docs/glassbar-dynamic-island-now-playing.png" alt="Dynamic Island for Windows: now playing pill with live equalizer" width="340">
</p>

## Screenshots

| Control Center | Wi‑Fi | Weather | Calendar & timer |
|:---:|:---:|:---:|:---:|
| <img src="docs/glassbar-control-center.png" alt="Glassbar Control Center for Windows 11: Wi-Fi, Bluetooth, dark mode, brightness, volume, CPU and RAM" width="230"> | <img src="docs/glassbar-wifi-panel.png" alt="Glassbar Wi-Fi panel: nearby networks and one-click connect" width="230"> | <img src="docs/glassbar-weather-panel.png" alt="Glassbar weather panel with hourly and 6-day forecast from Open-Meteo" width="230"> | <img src="docs/glassbar-calendar-timer.png" alt="Glassbar clock panel with month calendar and quick timer" width="200"> |

<p align="center">
  <img src="docs/glassbar-tray-icons.png" alt="Glassbar system tray icons drop-down" width="220">
</p>

<p align="center">
  <img src="docs/glassbar-dock-magnification.gif" alt="Glassbar Dock for Windows 11 with macOS-style magnification" width="735">
</p>

> 🇪🇸 Barra superior y Dock estilo macOS para Windows 11, nativos y ligeros, hechos en Rust. En español y en inglés.

**[Download the latest release](https://github.com/PelayoNaredo/glassbar/releases/latest)** · one small .exe, no admin rights, installs or runs in place.

## Features

- **macOS-like top bar** that reserves its own space on screen (AppBar), so maximized windows never cover it — it even recovers after sleep, lock/unlock, display or DPI changes and Explorer restarts.
- **Global app menu** (File, Edit, View, Go, Window, Help) acting on the active window, with macOS-style menu hopping.
- **Always on top** and **transparency** (100 % to 50 %) for the active window, from the app's name menu in the bar.
- **Hot corners**: rest the pointer in a screen corner to show the desktop, see all windows, open search or lock (*Settings → General → Hot corners*). In `config.ini` (`esquina_ti/td/bi/bd`) a corner can also open Control Center (`control`), Mission Control (`mision`), notifications (`avisos`) or turn the display off (`pantalla`).
- **Alt+drag** (off by default): hold Alt and drag anywhere in a window with the left button to move it, or with the right button to resize it from the nearest corner (*Settings → General → Windows*).
- **Rounded corners everywhere** (off by default): old apps that still show square corners get Windows 11 rounded ones when they become active; apps that ask for square corners on purpose are left alone.
- **Window layouts**: search `save layout work` (or `guardar diseño trabajo`) to remember where every open window is, then `layout work` to put them back and open the apps that are missing. Glassbar also remembers where your windows were for each set of displays and puts them back when you plug or unplug one (`recordar_ventanas = 0` turns it off).
- **Dynamic Island for Windows**: a central pill that shows now-playing music (album-art colors, live equalizer, progress), timers, volume/brightness HUDs and low-memory alerts.
- **Island card**: click the island and it grows into a large card (like the expanded Dynamic Island), then shrinks back into it — see below.
- **Media controls** for Spotify, YouTube Music and any app using Windows media sessions.
- **Control Center**: Wi‑Fi, Bluetooth, volume, brightness and quick toggles. The brightness slider also drives **external monitors over DDC/CI** (and is the only one on desktop PCs). *Settings → General → Control Center* hides the blocks you don't use (toggles, brightness, per-app volume, system stats, power buttons).
- **Wi‑Fi panel**: nearby networks with signal strength and one-click connect to saved networks.
- **Weather panel** powered by [Open‑Meteo](https://open-meteo.com) (no API key): current conditions, hourly and 6‑day forecast, animated icons.
- **Calendar & clock** with month navigation and a quick timer.
- **Search** (the magnifier): Start-menu apps (Store apps too), files and folders from the Windows Search index, Settings pages, a calculator and web search. Keyboard driven: type, ↑/↓, Enter; Ctrl+Enter opens a file's folder. If [Everything](https://www.voidtools.com) is running, file results come from it (the whole disk, instantly).
- **System tray** icons, battery and user avatar. Glassbar's own icon in the hidden-icons panel opens Settings.
- **Bluetooth** icon next to Wi‑Fi with a devices panel and an island notice when a device connects.
- **Cascading entrance animations** in the panels.
- **Game mode, automatically:** with a fullscreen app (games, video, F11) the bar, island, Dock and widgets hide, and background refreshes (news, stocks, CI, system stats) pause until you leave it.
- **Dock** (optional): pinned and open apps on real glass, magnification, live window previews, drag to reorder, file drops, and a position at the **bottom, left or right** of the screen.
- **Alt+Tab switcher** (optional, off by default): a glass panel with live window thumbnails or big icons; Alt+Shift+Tab goes back, releasing Alt switches, Esc cancels, Alt plus the key above Tab shows only the current app's windows. Turn it on in *Configuración → Atajos de teclado*; when it's off Glassbar leaves those keys alone, and with an admin app in front you get the Windows one.
- **Start menu** (optional, off by default): tapping the Windows key alone (or Ctrl+Esc) opens a glass panel with your Dock's pinned apps, the apps you use most, recent files, your account and the power buttons; start typing and it turns into the search. Win+letter shortcuts stay with Windows. Turn it on in *Configuración → Atajos de teclado → Menú Inicio*; when it's off Glassbar leaves those keys alone.
- **Several displays**: a menu bar on every display (the one you work on stays lit, the others dim), and you choose which display gets the main bar and the Dock.
- **AI assistants in the bar**: Claude, Codex, Gemini and OpenCode show up only while they are running, with their usage next to the icon.
- **22 desktop widgets**, in 7 sizes with alternative designs: calendar, weather, music, system, storage, projects, phone, visualizer, photos, world clocks, to-do, countdown, news, stocks, notes, links, habits, batteries, network, screen time, GitHub and your own custom widgets.
- **Updates itself** from *Settings → About*, only when you click, after checking the file's size and SHA-256.
- **Spanish and English**, plus Portuguese, French, German, Chinese and Japanese translated by the community; it follows Windows or your choice.
- **Native & tiny**: a single small `.exe`, Direct2D/DirectWrite rendering, per-monitor DPI aware, near-zero idle CPU.

### Island card

<p align="center">
  <img src="docs/glassbar-island-card-music.png" alt="Glassbar island card: big album art, seekable progress, ±15 s and media controls" width="380">
  &nbsp;
  <img src="docs/glassbar-island-card-timer.png" alt="Glassbar island card: big timer ring with +1 min, pause and stop" width="340">
</p>
<p align="center">
  <img src="docs/glassbar-island-card-shelf.png" alt="Glassbar island card: file shelf with drag and drop" width="380">
  &nbsp;
  <img src="docs/glassbar-island-card-glance.png" alt="Glassbar island card: glance with clock, weather, battery and shortcuts" width="360">
</p>

Click the island and it widens, drops down and turns into a card; the album art (or the timer ring) travels from the pill to its place in one piece. It closes when the mouse leaves it, with a click outside or with Esc, and shrinks back into the island.

- **Music**: big album art, title on two lines, a progress bar you can drag, ±15 s jumps (only when the player allows seeking), and the album-art color as background.
- **Timer & Pomodoro**: big ring with rolling digits, +1 min, pause/resume, stop, skip phase, today's focus blocks and *Repeat* when it ends.
- **Shelf**: drag files onto the island and the card opens with a drop zone; files can be opened, shared, removed or dragged out to another app.
- **Glance** (optional): clock, date, weather, battery, weekly Claude usage and shortcuts (caffeine, Pomodoro, color picker, screenshot).
- Tabs appear when there is more than one thing to show. Notices (volume, brightness…) slide in at the top of the card while it is open.
- Keyboard: Space plays/pauses, ←/→ jump 5 s, ↑/↓ change the volume, Esc closes. Middle-click on the island plays/pauses.
- Respects Windows' *Animation effects* setting (fades instead of springs). Options in the bar's right-click menu: open with a click, open on hover, glance on an empty island.

### Desktop widgets

![Glassbar desktop widgets for Windows 11: system, music with YouTube Music queue, phone, calendar, projects, weather and storage](docs/glassbar-desktop-widgets.png)

<p align="center">
  <img src="docs/glassbar-search.png" alt="Glassbar search panel: apps, settings, files and web search" width="460">
  &nbsp;
  <img src="docs/glassbar-phone-widget.png" alt="Glassbar phone widget for Phone Link: battery, latest photos and phone notifications" width="200">
</p>

Large, animated widgets that sit on the desktop (under your windows), rendered with Direct2D + DirectComposition on the GPU. Drag them anywhere — their positions are saved — resize them to one of 7 sizes, pick an alternative design and floating (no background) or glass-card style. Turn each one on or off in Settings.

- **Calendar** with timers and day details.
- **Weather** with an animated hourly curve, sunrise/sunset and 6-day forecast.
- **Music**: album art, seekable timeline, controls and your real **YouTube Music queue**.
- **System**: live CPU, RAM and network graphs plus top apps.
- **Storage & recycle bin**: drives, what's taking space in the bin, empty it or run Storage Sense.
- **Projects**: local Git repos and your GitHub repos, opened in Explorer, VS Code or a terminal.
- **Phone (Phone Link)**: a Phone Link–style header (phone frame with your wallpaper, name, battery, connection), shortcuts to messages, calls and photos, your phone's 3 latest photos and the phone notifications Phone Link mirrors to Windows.

## User guide

Coming from a Mac? [docs/FROM_MACOS.md](docs/FROM_MACOS.md) maps each macOS habit to where it lives in Glassbar.

> The interface is in Spanish, English, Portuguese, French, German, Chinese or Japanese (it follows Windows, or pick one in *Settings → General*). Labels below are given in English with the Spanish name in *italics* where it helps.

### The bar

| Where | Click | Right-click / other |
|---|---|---|
| Logo (left) | Control Center | — |
| App menus | Menus of the active window (File, Edit, View…) | Hover across menus to hop between them |
| Island (centre) | Opens the **island card** | Middle-click: play/pause · Horizontal swipe (touchpad / tilt wheel): next/previous track |
| Search (magnifier) | Search panel | — |
| Tray arrow | Hidden tray icons (blue dot = an icon wants attention) | Glassbar's own icon there opens **Settings** |
| Wi‑Fi | Networks, one-click connect | — |
| Bluetooth | Radio switch, paired devices (type, status, battery), *Add device…* | — |
| Battery | Charge, time left, **battery health** (capacity left vs. new, charge cycles) | Optional notice at **80 %** while charging |
| Weather | Hourly and 6-day forecast | — |
| Clock | Calendar and quick timer | — |
| Empty part of the bar | — | Short menu: *Configuración…*, widgets, desktop face, presentation mode, caffeine, Pomodoro, color picker, quick note, quit |

When a window is maximized the bar turns solid and joins it (can be turned off in Settings). With fullscreen apps it hides itself.

### The island

The pill in the middle shows what is going on: music, timers, calls (with mute), downloads, charging time, volume/brightness, Wi‑Fi and Bluetooth connections, camera/mic in use, low battery, disk almost full, high CPU…

Click it to open the **card**:

- **Music**: big artwork, draggable progress, ±15 s, controls.
- **Timer & Pomodoro**: ring, +1 min, pause, skip phase, *Repeat*.
- **Call**: mute and go back to the call app.
- **Audio**: choose the output device, volume and mute.
- **Shelf**: drop files on the island (or **shake the mouse while dragging a file** to get a drop basket next to the cursor). Open, share, drag out, **ZIP**, **convert to PNG/JPG**, **copy text from an image (OCR)**, **halve an image**, **copy a file's SHA-256** and, if `ffmpeg` is installed, **compress a video**; **Quick look** previews a file in a window (Esc or Space closes it).
- **Your own shelf actions**: put scripts (`.ps1`, `.cmd`, `.bat` or `.exe`) in `%APPDATA%\glassbar\acciones\<extension>\` (or `acciones\todos\` for every file) and they show in a file's menu by their name; each one gets the file's path as its only argument.
- **Glance** (optional): clock, weather, battery and shortcuts.

Card keys: `Space` play/pause · `←`/`→` ±5 s · `↑`/`↓` volume · `Esc` close.

### Search

Open it with the magnifier and type. `↑`/`↓` to move, `Enter` to run, `Ctrl+Enter` opens a file's folder, `Ctrl+K` shows the result's actions (open with, quick look, copy path or name, send to the shelf, properties, run as administrator), `Ctrl+Y` turns on a **preview to the right** that follows the selected file (PDF, Office, text and code, images and videos, through the same previewers as File Explorer). With the box empty you see recent items and the last copied texts.

**Bookmarks** from Chrome, Edge, Brave, Vivaldi and Opera show up as you type (read on your PC, never sent anywhere; Firefox keeps them in a database Glassbar doesn't read).

**Go to** a window or browser tab: `go to inbox` (or `ir a …`) lists open windows and Chrome/Edge/Brave/Firefox tabs with that title; Enter brings it to the front. Tabs are read with UI Automation only after you type `go to`.

**File filters**: `type:pdf` (or `tipo:pdf`), `today`, `yesterday`, `week`, `month`, and `"some words"` in quotes to look inside files (for the file types Windows indexes by content). Example: `report type:pdf week`.

**Your own keywords**: put lines like `wiki = https://en.wikipedia.org/wiki/{}` or `work = C:\Projects` in `%APPDATA%\glassbar\palabras.txt`; typing the keyword (plus the text for `{}`) opens that site, folder, file or program.

**Text snippets**: put lines like `;sig = Best regards,\nAlex` in `%APPDATA%\glassbar\fragmentos.txt` and typing `;sig` in any app replaces it with the text (`\n` is a new line). Search `snippet` to list them and paste one into the app you were using. Glassbar only keeps the last 32 typed characters in memory to spot a keyword, never on disk, and only while the file has snippets.

Search **learns from you**: what you pick for a given text climbs to the top the next time you type it (kept locally in `aprendido.txt`; nothing is learned in presentation mode).

| Type | What it does |
|---|---|
| an app, file, folder or setting name | Opens it (Start menu apps, Windows Search index, Settings pages, including **mobile hotspot**, **battery saver**, **wireless display** and **project**) |
| a Glassbar setting (`accent`, `hot corners`, `dock`…) | Opens Glassbar's Settings on that section |
| `2*(3+4)` | Calculator (`Enter` copies the result) |
| `10 km to mi`, `5 kg en lb`, `30 c to f` | Unit conversion |
| `5 min`, `timer 90s`, `1h 30m` | Starts a timer in the island |
| `yt cats`, `gh glassbar`, `w Madrid`, `maps cafe`, `tr hello`, `r rust`, `img dogs`, `so borrow`, `crates serde`, `npm react` | Searches that site |
| `:fire` | Emoji picker |
| `#ff8800`, `rgb(255,136,0)` | Colour preview |
| `left`, `right`, `top`, `bottom`, `max`, `almost`, `center`, `min` (or *izquierda*, *maximizar*…) | Snaps the window you were using |
| `uuid` · `password 24` · `b64 text` · `ts 1700000000` · `ip` · `lorem` | Dev tools (`Enter` copies) |
| `lock`, `sleep`, `dark`, `mute`, `shot`, `desktop`, `trash`, `taskmgr`, `restart`, `shutdown` | System commands |
| `clean` (*limpiar*) · `old downloads` | **Deletes temp files** older than a day (files in use stay) · moves downloads older than 90 days **to the Recycle Bin** · *Startup apps* opens the list of apps that start with Windows |
| `ports` (*puertos*) | Dev servers listening on this PC: `Enter` opens `localhost:<port>`, `Ctrl+Enter` stops that process |
| `git` (*rama*) | Branch and uncommitted changes of the repo you have open (VS Code, terminal, Explorer…; matched by the window title), or of your latest projects. `Enter` opens the folder, `Ctrl+Enter` its GitHub page |
| `docker` · `wsl` | Docker containers and WSL distros with their state: `Enter` starts or stops a container, opens a distro in a terminal or shuts it down |
| `tokens` | Tokens Claude Code and Codex used today, per project, with the week as a tiny bar chart. Read from their own logs on this PC; nothing is sent anywhere |
| `agents` (*agentes*) | Claude Code sessions working right now: folder, last tool used and when. `Enter` takes you to its window |
| `caffeine`, `pomodoro`, `picker`, `note`, `face`, `present`, `settings` | Glassbar tools |
| anything else | Web search |

The clipboard history skips passwords and anything password managers mark as private. **Ctrl+Enter** on a clipboard row pins it (pinned items come first and are kept); search `keep clipboard` to also keep the history between sessions. Whatever is kept is encrypted with your Windows account (DPAPI) in `%APPDATA%\glassbar\portapapeles.dat`; by default the history lives only in memory.

### Desktop and widgets

- **Two desktop faces**: one for widgets, one for your icons. **Double-click an empty spot of the desktop** or press **`Win+Alt+W`** to switch.
- **Turn widgets on/off** in *Configuración → Escritorio y widgets*. New widgets start hidden.
- **Move**: drag the widget. Positions are saved; widgets never overlap.
- **Size**: drag the handle in the bottom-right corner (it snaps to the nearest size), or right-click → *Tamaño*, or choose it in Settings. Sizes: Small, Medium, Strip, Tall, Large, Column, Extra large. The content changes with the size.
- **Design**: right-click → *Diseño*, or in Settings. Each widget has alternative designs (e.g. Weather *Sky*/*Minimal*, Music *Artwork*/*Vinyl*/*Cassette*, Clocks *Eye*, Storage *Tubes*); each design offers only the sizes where it makes sense.
- **Style**: floating (no background) or glass card.
- **Arrange**: *Ordenar widgets* (bar right-click menu, any widget's right-click menu or *Configuración → Escritorio y widgets*) first shows a preview: thin outlines with each widget's name where it will land, plus a small floating bar with *Aplicar*, *Otra opción* (cycles the 3-4 best layouts), the anchor (the four corners, top, left, right or centre), how much to use (*Lo justo*, a third, half or the whole screen, where the widgets spread out with even gaps) and *Cancelar*; Enter applies, Esc cancels and the arrow keys switch layouts. Search `arrange`/`ordenar` arranges straight away. Layouts are scored for a tidy, rectangular block with straight edges, few gaps and a shape that suits the area, and widgets that were close stay close. Widgets keep their size and never overlap; *Fijar en su sitio* (widget right-click menu) pins one so the rest arrange around it, and *Bloquear posición* also locks it against dragging and resizing by hand (clicks still work). Undo with *Deshacer orden* (or by clicking the island notice) until you move something by hand, and turn on *Ordenar solos* to re-arrange whenever a widget is added, removed or resized. When dragged by hand, a widget snaps to the grid if dropped close to a grid spot (an outline shows where; *Ajustar a la rejilla al mover* in Settings). When the resolution, DPI or monitors change, Glassbar restores the layout it remembers for that monitor setup, or else moves back anything left off-screen or overlapping.
- **Swap and widget layouts**: drop a widget clearly on top of another (its centre inside it, or more than 40 % overlap) and the others make room while you drag: widgets of the same size swap places; otherwise the dragged one stays where you drop it (on the grid) and only the widgets it covers move to the nearest free spot. Pinned widgets never move, `Esc` cancels and *Deshacer orden* undoes it. *Perfiles de widgets* (bar menu, widget right-click menu, *Configuración → Escritorio y widgets*, or search `perfil <name>` / `layout <name>`) applies complete layouts — which widgets, their size, design, position and pins — with the same preview as arranging (arrows switch layouts) and can be undone; there are six built-in ones (Essentials, Productivity, Music, Information, Full dashboard, Minimal) and you can save, rename and delete your own (`%APPDATA%\glassbar\widgets_perfiles.ini`). Positions are stored relative to the grid and the nearest corner, so layouts work at other resolutions.
- **Smart stacks**: several widgets of the same size can share one spot, like the iOS/macOS Smart Stack — right-click → *Apilar con…*, or hold **`Ctrl`** while dropping a widget onto another of the same size. Scroll the mouse wheel over the stack (always over its dots on the right edge; elsewhere when the widget doesn't use the wheel itself) to slide to the next one; *Sacar de la pila* takes the front one out. With *Rotación inteligente* (on by default) each stack shows the most useful widget by itself: calendar in the morning, weather at midday, projects in the afternoon, photos and clocks at night, music whenever something is playing.

Widgets: Calendar, Weather, Music, System, Storage, Projects, Phone (Phone Link), Visualizer, Photos, World clocks, To-do, Countdown, **News**, **Stocks**, **Notes**, **Links and folders**, **Habits**, **Batteries**, **Network**, **Screen time** and **GitHub**.

- **News**: in *Configuración → Noticias* pick Google News topics, country and language, add your own RSS/Atom feeds (checked when you add them), mute words and hide outlets. Headlines show the outlet's icon and, when the feed carries a photo (most outlet feeds do; Google News doesn't), a thumbnail — with a featured headline over a large photo in the big sizes. The same story from several outlets shows once (`+2`), opened headlines are dimmed. *Mostrar imágenes* turns photos and icons off (loading them contacts the outlets); they are cached in `%APPDATA%\glassbar\noticias_img` for a week (40 MB max).
- **Stocks**: in *Configuración → Bolsa* search a company by name (`santander` → `SAN.MC`), reorder by dragging, and choose the chart period, % or amount and refresh rate. Each symbol has a market-state dot (open, pre-market, after hours, closed; crypto is 24 h with a 24-hour change) and the time of its last price; the big chart marks the day's high and low, shows a crosshair with price and time on hover, and a day-range bar shows where the price sits. *Avisos de precio* (`SAN.MC > 7,20`) show a notice in the island once per crossing. In *Banda*, symbols that don't fit scroll as a ticker (paused on hover and with reduced motion). Data from Yahoo Finance.
- **To-do / Countdown / Clocks**: edit them directly in the widget.
- **Analog and flip clocks**: two more designs for Clocks: *Analógico* (one big local clock that turns light by day and dark at night, with the date) and *Paletas* (a flip clock of the time, with seconds in the strip size; follows the bar's 12/24 h setting).
- **Quote of the day**: a *Frase del día* design for Notes with a different public-domain quote each day (no network); click it for another one.
- **Batteries**: the PC battery (with a bolt while charging) and every connected Bluetooth device that reports its level, lowest first; rings in small sizes, bars in tall ones.
- **GitHub**: open pull requests, open issues and the last Actions run of up to 3 public repos listed in `github.txt` (`owner/repo`, one per line). Public API without a token, checked every 15 minutes; click a repo to open its PRs (or its Actions if CI failed).
- **Screen time**: how long each app has been in front today and the last 7 days (idle time, the desktop and the lock screen do not count). It only counts while the widget is on, and the data stays in `tiempo_pantalla.txt` on your PC (30 days).
- **Network**: Wi-Fi name (or cable), local IP, public IP only when you click it, and a download speed test on click (10 MB from Cloudflare). Nothing is fetched at startup and nothing is saved.
- **Habits**: daily habits from `%APPDATA%\glassbar\habitos.txt` (one per line); click one to mark it done today, see the last days as dots and your current streak. The history stays in `habitos_hechos.txt`.
- **Links and folders**: an iOS-style grid of shortcuts (icon and name) read from `%APPDATA%\glassbar\enlaces.txt`, one `Name = target` per line (a website, folder, file or app; `%VARIABLES%` work); click one to open it, right-click a shortcut to edit the file.
- **UV index**: the Weather widget's *Sol* tile also shows today's maximum UV index (Open-Meteo, same request).
- **Air quality**: the large Weather widget swaps the *Tomorrow* tile (tomorrow is already in the day columns) for the European air quality index and its band, from Open-Meteo's keyless air quality API.
- **Rain soon**: when rain starts or stops in the next two hours, the Weather widget's *Rain* tile says so ("starts in 30 min", "stops in 15 min"), from Open-Meteo's 15-minute forecast.
- **Notes**: a sticky note on the desktop with the text of `%APPDATA%\glassbar\notas.txt` (first line as title, `- ` for bullets); click it to edit the file in your default editor and the widget updates as soon as you save.

### Dock

![Glassbar Dock on Windows 11: pinned apps on glass with magnification and the app name](docs/glassbar-dock-windows-11.png)

An optional macOS-style Dock at the bottom, left or right of the display you choose, **off by default** (turn it on in *Configuración → Dock*). It sits on real glass that bends your actual wallpaper at its edge (with an animated wallpaper the glass is simply clear; with a window behind it, it turns solid instead of faking the wallpaper).

- **What's in it**: your pinned apps (the first time, the ones pinned to the Windows taskbar; if they can't be read, File Explorer, your default browser, Terminal and Settings), then open apps that aren't pinned after a thin divider, and the Recycle Bin at the end. Real app icons, a small dot under open apps (the active app's dot uses your accent colour) and pending notifications from the notification centre as a small neutral count (only if Glassbar already has notification access, which the Phone widget asks for).
- **Click**: opens the app; if it's open, brings it to the front; if it's already in front, minimizes it. With several windows, each click switches to the next one. **Middle-click**: new window. **Right-click**: its windows (pick one), *Abrir nueva ventana*, *Anclar al Dock* / *Desanclar del Dock*, *Cerrar*; on an empty spot, magnification, auto-hide and *Ajustes del Dock…*.
- **Drag** pinned icons to reorder them.
- **Folders**: turn on Downloads or Documents in *Configuración → Dock*; a click on the folder lists its 12 most recent items, and one more click opens any of them.
- **Hover**: the app name, and magnification if it's on (never with Windows animation effects off).
- **Options** (*Configuración → Dock*): position on screen (left, bottom, right), icon size, magnification and its size, indicators for open apps, bounce while apps open, auto-hide (shows when the pointer touches its edge), open apps on/off, Recycle Bin on/off, and **Ocultar la barra de tareas de Windows** (off by default). When the Dock doesn't auto-hide it reserves its space like the taskbar, so maximized windows stop above it.
- **More Dock options**: alignment along the edge (centre, start or end); **smart hide** (it only steps aside while a window touches it); one icon per window instead of per app for open apps; the last three apps you closed after the open ones; and **Win+Alt+1…9** to open or bring the app in that place (off by default; Windows keeps Win+number for itself). Right-click an empty spot to **add a separator or a space**, then drag it where you want it. The **mouse wheel** over an icon steps through that app's windows, and right-click a window preview to minimize, maximize or close it.
- **Minimize effect**: *Efecto al minimizar* (None by default, Scale or Genie) sends a minimizing window's image into its Dock icon, drawn by Windows' own DWM thumbnails on a click-through layer (nothing is copied by the CPU, and nothing runs while idle). Windows' own minimize animation is left alone, so it looks best with *Animate windows when minimizing and maximizing* turned off.
- **Files and websites in the Dock**: drop files or folders on an empty part of the Dock to pin them, or search `pin https://…` to pin a website (its shortcut is kept in `%APPDATA%\glassbar\webs`).
- **Any icon size**: drag a separator of the Dock up or down to resize it freely (28 to 80), as in macOS; picking Small, Medium or Large in Settings goes back to the presets.
- **Launchpad**: the first icon of the Dock opens every Start menu app in a full-screen grid over your blurred wallpaper, page by page (wheel or arrow keys, dots at the bottom); type to filter, `Enter` opens the first match, `Esc` or a click on an empty spot closes it. Also from search (`launchpad`, `apps`) or a shortcut you set in *Configuración → Atajos de teclado*; turn the icon off in *Configuración → Dock*.
- **Recycle Bin**: a click shows the last things you deleted (and when), with **Undo last deletion** (puts it back where it was), *Open* and *Empty*.
- **Dock that follows you** (several displays): with *El Dock sigue al ratón* on, push the pointer against the Dock's edge of another display for a moment and the Dock moves there, as in macOS.
- **Jump lists**: right-clicking an app shows its *Recientes* (the files Windows lists for it, as in the taskbar's jump list) for apps that have an app ID (Store apps and many desktop apps).
- **Hiding the Windows taskbar** is always reversible: Glassbar sets the taskbar to auto-hide and hides it on every monitor, after writing down how it was in `%APPDATA%\glassbar\barra_windows_oculta.ini`. It's put back when you turn the option or the Dock off, quit Glassbar, sign out or shut down, or if Glassbar crashes; if Glassbar was killed, it's fixed the next time it starts.

Pinned apps and options live in `%APPDATA%\glassbar\dock.ini`.

### Tools

| Tool | How |
|---|---|
| **Share screenshot** | Search `screenshot` or `captura`: captures the screen with the bar, adds a small "Glassbar" mark in the bottom-right corner, saves it to `Pictures\Glassbar` and copies the image to the clipboard |
| **Annotated screenshot** | Bar menu or search `annotate` / `anotar` (optional global shortcut, off by default): drag to pick an area (with its size), mark it with arrows, rectangles, text, pixelate or a pen, then copy (Ctrl+C), save to `Pictures\Glassbar` (Ctrl+S) or pin it on screen as an always-on-top image (drag to move, wheel to scale, double-click or Esc to close) |
| **Caffeine** (keep the PC awake) | Bar menu, search `caffeine` or `caffeine 2h` |
| **Pomodoro** | Bar menu or search `pomodoro`; controls in the island card |
| **Named timers, stopwatch and alarms** | Search `timer 10 pasta` (a second timer waits in the background and tells you when it ends), `stopwatch` (click the island for a lap, × to stop), `alarm 7:30 weekdays gym` (`every day`, `weekdays`, `weekend` or once); `alarms` lists them, Enter removes one |
| **Close a stuck app** | Search `kill chrome` (or `processes` for the ones using most memory): grouped by program with their memory and CPU use; Enter force-closes all of them, Ctrl+Enter asks their windows to close (so the app can offer to save). Windows' own processes are never offered |
| **Time zones and currency** | Search `time in tokyo`, `15:00 in new york` or `9am london to sydney` (Windows' own time zones, offline, daylight saving included), and `100 usd in eur`, `50 € to yen` or `20 pounds` (European Central Bank daily rates, refreshed every 12 h). Enter copies the result |
| **Clock options** | *Configuración → Barra de menús → Reloj*: seconds, a second clock (`Tokyo 21:32`; or search `clock tokyo`) and your own format (search `format ddd d/MM HH:mm`: `ddd` weekday, `d`/`dd`, `MMM`/`MM`, `yy`/`yyyy`, `HH`/`hh`, `mm`, `ss`, `tt`) |
| **Keyboard language and virtual desktop in the bar** | Two more bar items (off by default): the keyboard language of the active window (`ES`; click for the next one) and the current virtual desktop (`2`; click for Mission Control, scroll to switch). They only show with more than one layout or desktop |
| **Bar gestures** | *Configuración → Barra de menús → Gestos*: what the scroll wheel does outside the island (volume, brightness or desktops), and what a double click or middle click on an empty spot does (maximize the active window, show the desktop or Mission Control) |
| **Shadow and window title** | *Configuración → Barra de menús*: how strong the shadow under the bar is (none, soft, normal, strong) and whether it is neutral or tinted with the accent colour, and the active window's title in grey next to the app name (without the trailing `- Google Chrome`) |
| **Power mode, night light and VPN** | Three more bar items (off by default), each with its menu: Windows 11's power mode (best efficiency, balanced, best performance), night light on or off, and your Windows VPNs to connect or disconnect (`rasdial` with saved credentials; otherwise Settings opens). Each only shows if this PC has it |
| **Now playing as text, Bluetooth battery** | A *Now playing* bar item (off by default) shows the song as text, for those who turn the island off; click it for the card. The Bluetooth icon carries the lowest battery of what's connected (headphones, mouse) |
| **Separators and a spacer** | Two thin separators and a spacer you place in the bar like any other item, to group icons |
| **Island position and shape** | *Configuración → Isla y tarjeta*: the island in the center, or next to the left or right items; pill or rounded shape; with or without the edge light and the album-color glow |
| **Choose your notices, and their history** | *Configuración → Isla y tarjeta → Qué avisos salen*: turn island notices off by kind (volume and brightness, battery, network, keyboard, desktops, copy, USB and audio, downloads, camera, system, AI, stocks, calendar). The *At a glance* card lists the last three notices worth remembering, with their time |
| **Focus** | Right-click the bar → *Focus* (30 min to 4 h), or search `focus 45` / `dnd 1.5 h`: the island keeps its notices to itself for that long (the timer, alarms and low battery still show), with a small lilac moon next to it. It doesn't touch Windows notifications. With profiles in use, *Focus → With profile* switches to that profile while focusing and back to the previous one when it ends |
| **Pomodoro stats** | Each finished focus block is kept with its date. Search `pomodoros` for this week (blocks per day and total time); Enter copies a CSV of every day |
| **Screen recording and printing** | When an app records or shares the screen (Windows' capture API, the same privacy list as the camera), a red dot with the elapsed time sits next to the island. Printing shows the document's name in the island, and again when it's done |
| **Two players at once** | When two apps are playing (Spotify and a browser, say), right-click the island → *Follow in the island* to pick which one it shows |
| **Notice sound** | *Configuración → Isla y tarjeta → Avisos → Sound*: Windows' own notification sound with the notices that go to the history (off by default) |
| **GitHub Actions** | Search `ci owner/name` to follow a public repository's workflows: a bar item (off by default) shows the last run (running, passed or failed; click opens it), and the island tells you when a run you saw running finishes. Uses GitHub's public API without a token (every minute while a run is going, every 5 minutes otherwise) |
| **Quick translation** | Search `translate` for the copied text, or `translate some words`: on Enter it goes to MyMemory (free, no key, detects the source language), the translation is copied and the island shows it. Nothing is sent until you press Enter |
| **Definitions** | Search `define photosynthesis` (or `what is …`): on Enter the first paragraph of Wikipedia in your language is copied and shown in the island; Ctrl+Enter opens the article. Nothing is sent until you press a key |
| **Ask your AI** | Search `ask how do I…` (or `preguntar …`): one row per assistant you have installed (Claude Code, Codex, Gemini CLI, Copilot CLI, Cursor Agent, Aider or Ollama) opens it in a terminal with the question already sent. The question is passed through a temporary file, so it is never run as a command. Search `ollama` to see the models Ollama has loaded and how much GPU memory they use |
| **Synced lyrics** | *Configuración → Isla y tarjeta → Synced lyrics* (off by default): the island shows the line being sung in place of the artist, from [LRCLIB](https://lrclib.net) (free, no key). Only the title, artist and length are sent, once per song |
| **Color picker** | Bar menu or search `picker`; click a pixel to copy its HEX |
| **Quick note** | Bar menu or search `note`. Hidden from screenshots and screen sharing |
| **Presentation mode** | Bar menu or search `present`. Hides widgets and notices |
| **Profiles and themes** | *Configuración → Perfiles y temas*: Work / Leisure / Personal, accent colour (a preset, your Windows colour or **one taken from your wallpaper**, updated when the wallpaper changes), export/import `.glassbartema`; **export or import your whole setup** (settings, widgets, Dock and your lists) as one `.glassbarconfig` file to move it to another PC or keep it in a cloud folder |
| **Live glass editor** | *Configuración → Perfiles y temas → Cristal*: blur behind panels and menus (none, soft, strong), tint, light edge and Dock refraction, corner radius and shadow, plus the typeface; changes show instantly on the bar, island, Dock and open panels (only the typeface restarts Glassbar). *Restablecer* goes back to the default glass, and the values travel in exported `.glassbartema` themes (older themes keep the default glass) |
| **Simple mode** | *Configuración → General → Modo simple*: just the bar and the island. One switch turns off the widgets and the Dock, and turning it off brings back whichever of them you had on |
| **Animations** | *Configuración → Aspecto*: *Sin animaciones* stops panels, the island and widgets from moving even if Windows animations are on (Glassbar already follows Windows' own *Animation effects* setting), and *Velocidad de las animaciones* makes every spring slower or faster (slow, normal, fast) |
| **Typeface** | *Configuración → Aspecto → Tipografía*: Segoe UI Variable (default), Segoe UI, Bahnschrift or Cascadia for the bar, island, panels and widgets. Any installed family also works with `tipografia = Name` in `config.ini`. Glassbar restarts to apply it |
| **Network speed, CPU and memory in the bar** | *Configuración → Barra de menús*: turn on *Velocidad de red* (`↓ 1,8 M ↑ 210 K`) and *Procesador y memoria*. Updated every 2 s; click for Task Manager |

### Your own scripts in the bar

Like xbar or SwiftBar on the Mac. Put a script in `%APPDATA%\glassbar\scripts` (*Configuración → Barra de menús → Scripts → Abrir carpeta*), named `name.<every>.<ext>`, for example `ci.30s.ps1` or `bitcoin.5m.py` (`s`, `m`, `h` or `d`; `.ps1`, `.cmd`, `.bat`, `.py`, `.js` or `.exe`). The first line it prints shows in the bar; whatever comes after `---` is its menu:

```powershell
"CI 12/12"
"---"
"Open the dashboard | href=https://github.com/you/repo/actions"
"Run again | shell=C:\tools\rerun.cmd param1=--fast refresh=true"
"---"
"Details"
"--build: 2 min"
```

`href=` opens web and mail links, `shell=` or `bash=` (with `param1=`, `param2=`…) runs a command without a window, `refresh=true` runs the script again afterwards, `disabled=true` greys an item out, and lines starting with `--` go into a submenu. Other xbar parameters are ignored. Up to 8 scripts; each one gets 30 seconds. Glassbar only runs what you put in that folder.

### Theme gallery

The website has a [theme gallery](https://glassbar.pages.dev/themes/): an accent, the ink of the desktop widgets and their style. **Install** opens a `glassbar://tema?…` link, which the installed Glassbar handles: it shows what will change, asks, applies the theme and restarts the bar. Each theme can also be downloaded as a `.glassbartema` file for *Configuración → Perfiles → Importar tema*. To share yours, add an entry to [`web/src/config/themes.ts`](web/src/config/themes.ts) and open a pull request.

### Widget gallery

Right-click the bar → *Galería de widgets…* opens a window with a live-looking preview of every widget (rendered with demo data the first time, then cached). Click a card to add or remove that widget, or drag it out of the window and drop it where you want it on the desktop: it lands on the grid without covering another one.

### Custom widgets

The *Widgets propios* desktop widget (off by default; turn it on from the widgets menu) shows whatever your own scripts or URLs return. Each widget is a manifest in `%APPDATA%\glassbar\widgets` (*Configuración → Escritorio → Widgets propios*):

```json
{"titulo": "Builds", "script": "ci.ps1", "cada": "1m"}
{"titulo": "My server", "url": "https://example.com/status.json", "cada": "5m"}
```

The script (in the same folder) or the URL returns the data as JSON; everything is optional except `value` or `title`:

```json
{"title": "main", "value": "12/12", "subtitle": "3 min ago", "progress": 0.8,
 "link": "https://…", "items": [{"title": "tests", "value": 284}]}
```

With several manifests the widget shows one at a time (scroll or the dots to switch; they rotate every 10 s). Clicking opens `link` when it's a web address.

### Automations

*Configuración → Herramientas → Automatizaciones → Editar* opens `%APPDATA%\glassbar\automatizaciones.txt`: one rule per line, `when => do`, several actions separated by `;`. Glassbar checks every 2 seconds and runs a rule when its condition becomes true (not while it stays true). Keywords work in Spanish or English:

```text
time 09:00 weekdays  => widget profile Work; notify Good morning
open code.exe        => caffeine on
close code.exe       => caffeine off
wifi Office          => profile Trabajo
unplug               => volume 30
battery 20           => notify Plug in the laptop
desktop 2            => presentation on
displays 2           => arrange widgets
startup              => open https://calendar.google.com
sunset               => accent Orange
```

When: `time HH:MM [weekdays|weekend]`, `open`/`close <app.exe>`, `wifi <name>`, `plug`, `unplug`, `battery <percent>`, `desktop <n>`, `displays <n>`, `startup`, `sunrise`, `sunset` (times from the weather location). Do: `profile`, `widget profile`, `caffeine on|off|<minutes>`, `presentation on|off`, `volume <0-100>`, `notify <text>` (shown in the island), `open <path or URL>`, `run <command>`, `timer <minutes>`, `pomodoro`, `arrange widgets`, `accent <name|#RRGGBB|wallpaper|windows>` (so the look can follow the time of day without touching Windows' light or dark mode). The Settings row says how many rules are active and which lines it could not understand.

### Search extensions

Put a script named after a keyword in `%APPDATA%\glassbar\buscador` (*Configuración → Herramientas → Extensiones del buscador*), for example `gh.ps1`. Typing `gh glassbar` in the search runs it with `glassbar` as its argument, and the results it prints as JSON show up first:

```json
{"items": [{"title": "glassbar", "subtitle": "Rust · 12 stars", "arg": "https://github.com/PelayoNaredo/glassbar"}]}
```

Pressing Enter on a result opens `arg` if it's a web or mail address and copies it otherwise (`"action": "copy"` forces a copy, `"action": "open"` forces opening a web or mail address). A bare array instead of `{"items": …}` also works. This is Alfred's Script Filter format, so many existing ones work as they are. Each run gets 5 seconds.
### Windows notifications in the island

Turn on *Configuración → Isla y tarjeta → Notificaciones de Windows* and notifications from your apps also show briefly in the island, with the app's name and the text. Click it to open the notification's link (web or mail only) or the app. Do not disturb, full-screen apps and presentation mode are respected; phone notifications keep their own notice. Glassbar only reads Windows' notification store and never changes it. Replying or pressing a notification's buttons from the island isn't possible, because only the app that sent the notification can do that.
### Per-app volume and output

The control center lists every app that is playing sound, each with its own slider. Click an app's name to mute it; right-click it to send that app to another output (speakers, headphones, the TV…) while everything else stays where it is. Windows remembers the choice for that app. A small dot next to the name marks an app with its own output.
### Next event and "Join"

Paste your calendar's private iCal link in *Configuración → Barra de menús → Calendario* (copy it first: in Google Calendar it's *Settings → your calendar → Secret address in iCal format*; in Outlook, *Settings → Calendar → Shared calendars → Publish a calendar → ICS*). Glassbar reads it every 10 minutes. The clock panel shows the next two events with a countdown, and the island tells you 5 minutes before and when it starts. If the event has a Teams, Google Meet, Zoom or Webex link, **Join** opens it. Repeating events, exceptions and cancellations are understood; times with a named time zone are read as your local time.
### Activities from your own scripts

Any script can show its progress in the island, like a build or a backup:

```powershell
glassbar activity --title Build --progress 0.4
glassbar activity --title Build --progress 85%
glassbar activity --title Build --done      # or --failed
glassbar activity --clear
```

Without `--progress` the bar runs without an end. The island shows the percentage, and the title and bar when you hover it; `--done` and `--failed` show a short notice. An activity with no news for 15 minutes goes away by itself. The command exits with 0 if Glassbar got it and 1 if Glassbar isn't running. Spanish works too: `glassbar actividad --titulo Copia --progreso 40%`.

Other commands for scripts:

```powershell
glassbar timer 5m --name Tea     # a timer in the island (90s, 25m, 1h 30m…)
glassbar notify Backup finished  # a short notice in the island
glassbar profile 2               # switch to profile 1, 2 or 3
```
### Notices when an AI agent finishes or needs you

The island can tell you when Claude Code or Codex finishes a turn or asks for permission, and a click on the notice takes you to the terminal it runs in. If that window is already in front, nothing is shown. Hook the agent up once (use the full path to `glassbar.exe` if it isn't on your PATH, for example `%LOCALAPPDATA%\Programs\Glassbar\glassbar.exe`):

Claude Code, in `~/.claude/settings.json`:

```json
{
  "hooks": {
    "Stop": [{ "hooks": [{ "type": "command", "command": "glassbar agent --name claude --event done" }] }],
    "Notification": [{ "hooks": [{ "type": "command", "command": "glassbar agent --name claude --event input" }] }]
  }
}
```

Codex, in `~/.codex/config.toml`:

```toml
notify = ["glassbar", "agent", "--name", "codex", "--event", "done"]
```

Any other tool that can run a command works the same way (`--name gemini` or `--name opencode`).
### Settings

Open them from Glassbar's icon among the hidden tray icons, from the bar's right-click menu (*Configuración…*) or by searching `settings`. Everything is there: bar (position top/bottom, hide automatically, solid bar, Bluetooth icon), island and card (open on click/hover, glance, which notices to show), desktop and widgets (on/off, size, design, style), News, Stocks, weather location, profiles and themes, and *Iniciar con Windows*.

### Keyboard shortcuts

| Keys | Action |
|---|---|
| `Alt+Space` | Open search |
| `Ctrl+Win+↑` | Mission Control: every window side by side with live thumbnails, the virtual desktops on top (click one to switch, `+` for a new one); click a window to bring it forward, `Esc` to go back |
| `Ctrl+Alt+←` `→` `↑` `↓` | Active window to the left / right / top / bottom half |
| `Ctrl+Alt+Enter` | Maximize the active window |
| `Win+Alt+W` | Switch desktop face (widgets ↔ icons) |
| `Space` / `←` `→` / `↑` `↓` / `Esc` | In the island card: play-pause / ±5 s / volume / close |
| `↑` `↓` `Enter` / `Ctrl+Enter` | In search: move / open / open containing folder |

The first four rows are global and can be changed in *Configuración → Atajos de teclado*, where you can also give a shortcut to Settings, the Control Center, Caffeine, Pomodoro, the colour picker, the quick note, presentation mode, and to placing a window in thirds, two thirds or the centre. If another app already owns a combination, the row says so.

**Privacy:** no account, no analytics, no telemetry. Everything Glassbar connects to, and why, is listed in [docs/PRIVACY.md](docs/PRIVACY.md) (also under *Settings → About → Privacy*).

## Download

Grab `glassbar.exe` from the [latest release](https://github.com/PelayoNaredo/glassbar/releases/latest) and run it. It is still a single file with no dependencies, and it installs itself: a welcome window offers **Install** or **Try without installing** (with **Open when Windows starts** on by default). Either way, three short steps follow: desktop widgets on or off, the Dock on or off, and, with the Dock, whether to hide the Windows taskbar. Everything can be changed later in Settings.

- **Install** copies the exe to `%LOCALAPPDATA%\Programs\Glassbar`, adds a Start menu shortcut and an entry in *Settings → Apps → Installed apps*. Per user, no admin rights. The downloaded file is left alone.
- **Try without installing** runs it in place and doesn't ask again (install later from *Settings → About*).
- **Update:** run a newer `glassbar.exe` and choose **Update to vX.Y.Z**. Older files never downgrade silently. Each time the version changes, your previous settings are saved to `%APPDATA%\glassbar\copias` (the last 3), and *Import all settings* brings them back.
- **Beta channel:** turn on *Settings → About → Beta versions* to be offered pre-releases too; a final release always counts as newer than its betas.
- **Uninstall** from *Installed apps* (or `glassbar.exe --desinstalar`). It asks before deleting your settings in `%APPDATA%\glassbar`.
- **Scripts:** `--instalar --silencioso` (`--sin-arranque` to skip startup) and `--desinstalar --silencioso` (`--borrar-ajustes`).
- **Portable mode:** create a `glassbar-data` folder next to `glassbar.exe` and all settings live there instead of `%APPDATA%\glassbar` (handy on a USB stick); the welcome window doesn't offer to install.

If you were already using a loose `glassbar.exe`, the first run offers once to move it into place; Start with Windows follows the installed copy.

With [Scoop](https://scoop.sh) (portable, no installer):

```powershell
scoop install https://raw.githubusercontent.com/PelayoNaredo/glassbar/main/packaging/scoop/glassbar.json
```

Requirements: Windows 11 (Windows 10 may work but is untested), x64.

**Renamed from macbar.** Up to v0.7.0 the app was called *macbar* (`macbar.exe`). The first time Glassbar starts it copies `%APPDATA%\macbar` to `%APPDATA%\glassbar` and leaves the old folder untouched as a backup, and if the old version started with Windows it replaces that entry with its own, pointing to `glassbar.exe`. Only one of the two runs at a time: quit the old one before opening Glassbar.

## Configuration

Optional file `%APPDATA%\glassbar\config.ini`. Settings are grouped under `# ---- Section` headers (bar, island, Dock, look, weather, shortcuts, updates, general); opening it from Glassbar tidies it into those groups first, keeping your values and comments:

```ini
; weather location (otherwise it is detected automatically)
ciudad = Madrid
; or exact coordinates
; lat = 40.42
; lon = -3.70
; image shown inside the phone widget (set it by clicking the phone drawing)
; fondo_movil = C:\Users\you\Pictures\wallpaper.jpg
; island card: "pausar" makes a click on the island play/pause instead of opening the card
; tarjeta_clic = pausar
; open the card after hovering the island for a moment
; tarjeta_hover = si
; click the empty island spot to open the glance card
; tarjeta_vistazo = si
```

Widget positions and which widgets are on live in `%APPDATA%\glassbar\widgets.ini`.

**Phone widget notes.** It needs Phone Link linked to your phone. Phone Link's own databases are encrypted, so the widget only uses what Windows exposes: the notifications Phone Link mirrors as Windows toasts, the phone's files under `%USERPROFILE%\CrossDevice` (for the latest photos), and the battery shown in the Phone Link window (read while that window is open, then remembered). The wallpaper isn't readable anywhere, so you pick the image yourself.

## Build from source

```bash
git clone https://github.com/PelayoNaredo/glassbar.git
cd glassbar
cargo build --release
```

Run it with `MACBAR_DEMO=1` to replace personal data (name, account picture, Wi‑Fi networks, city, PC name) with placeholders — handy for screenshots.

The binary ends up in `target/release/glassbar.exe`. Needs a recent stable Rust toolchain (edition 2024) for `x86_64-pc-windows-msvc` or `-gnu`.

Want to help? See [CONTRIBUTING.md](CONTRIBUTING.md) (building, tests, translations, good first issues). Testing, screenshots and debugging variables: [docs/TESTING.md](docs/TESTING.md). Ideas that are open for anyone to pick up are in [ROADMAP.md](ROADMAP.md); what changed in each version is in [CHANGELOG.md](CHANGELOG.md).

Release binaries can be checked against the source: the [Build workflow](.github/workflows/build.yml) compiles `glassbar.exe` from a clean checkout with a pinned Rust version and prints its SHA-256 in the run summary.

## Translations

Spanish is the original and English ships in the code. Every other language is one plain text file in [`idiomas/`](idiomas/) (`pt`, `fr`, `de`, `zh`, `ja`), so you can improve one without touching Rust:

```
# en: Calendar
"Calendario" = "Calendário";
```

The left side is the Spanish text as it appears in the code; the `# en:` comment above gives the English. An empty translation falls back to English. Inside the quotes, write `\"`, `\\` and `\n` for a quote, a backslash and a line break; lines starting with `#` or `//` are comments. Keep every `{}` (they are slots for numbers or names). To try your changes without building, copy the file to `%APPDATA%\glassbar\idiomas\` and pick the language in *Settings → General → More languages*. When new texts are added to the code, `cargo test -- --ignored language_templates` updates all the files and keeps what is already translated; `cargo test` checks that every file is valid.

## FAQ

**How do I get a Mac menu bar on Windows 11?** Run Glassbar: it docks to the top of your primary monitor and reserves its space like the taskbar does.

**Does it replace the Windows taskbar?** No, it sits at the top and works alongside it. You can auto-hide the taskbar for a cleaner, more Mac-like desktop.

**Is it heavy?** No. It is plain Win32 + Direct2D and only redraws while something is animating. Widgets pause when your windows cover the desktop.

**Does the search replace Windows Search?** It opens from Glassbar's magnifier; Win+S still opens Windows' own search.

**Something looks wrong. What do I send?** Open *Settings → About → Diagnostics* and press **Copy**: it puts the version, Windows build, displays and options on the clipboard (nothing personal) so you can paste it into a [new issue](https://github.com/PelayoNaredo/glassbar/issues/new).

## Disclaimer

Glassbar is an independent open-source project. It is not affiliated with or endorsed by Apple, Microsoft or Anthropic. macOS is a trademark of Apple Inc.; Windows is a trademark of Microsoft Corporation.

## License

[MIT](LICENSE) © Pelayo Naredo

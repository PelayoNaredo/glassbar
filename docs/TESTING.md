# Testing and debugging

This page is for contributors. It lists the environment variables Glassbar reads for tests,
screenshots and debugging. All of them start with `MACBAR_`. None of them is needed to use the app.

Most comments in the code are in Spanish, so many values are Spanish words (`oscura`, `tarjeta`,
`secuencia`…). Type them exactly as shown.

## Running things safely

- Unit tests: `cargo test --release`.
  Some tests are marked `#[ignore]` because they touch the real system. Run those one at a time:
  `cargo test --release <test_name> -- --ignored`.
- Use `MACBAR_DEMO=1` so no real user data shows up (name, account picture, Wi-Fi networks, city,
  PC name, media, notifications…).
- Point `APPDATA` to a temporary folder so your real configuration in `%APPDATA%` is not touched.

PowerShell example:

```powershell
$env:APPDATA="$env:TEMP\gb_appdata"; $env:MACBAR_DEMO=1; .\target\release\glassbar.exe
```

Notes:

- The `*SHOT` variables (except `MACBAR_CARDSHOT`) and the self-tests marked "exits" run as a separate
  process. They do not take the single-instance lock, so they can run next to an open Glassbar.
- The other test variables start the full app (bar, island, Dock, widgets). It opens real windows.
  Close an open Glassbar first, or use `MACBAR_INSTANCIA`.
- Several variables only work together with `MACBAR_DEMO=1`. This is noted in each row.
- Files written to "`%TEMP%`" go to the folder returned by `std::env::temp_dir()`.

## Safe mode and fake data

| Variable | Value | What it does |
|---|---|---|
| `MACBAR_DEMO` | `1` | Demo mode. Replaces personal data with placeholders and plays fake media instead of reading the real media session. Some code only checks that the variable is set (see `src/main.rs`), most checks need exactly `1` (`src/sys.rs`). Many other variables need it. |
| `MACBAR_ICS_PRUEBA` | path to an `.ics` file | With `MACBAR_DEMO=1`: reads events from this local file instead of the real calendar. Covers the panel and the event notices. |
| `MACBAR_AVISOS_PRUEBA` | AUMID of a test app | With `MACBAR_DEMO=1`: shows Windows notifications in the island only from this app (exact match). Also writes the last one to `%TEMP%\glassbar_avisos.txt`. |
| `MACBAR_GRABATEST` | any | With `MACBAR_DEMO=1`: pretends the screen is being recorded (red dot with time next to the island). |
| `MACBAR_DLTEST` | any | With `MACBAR_DEMO=1`: a fake download that grows for 12 s in the island. At 16 s it also shows a battery/power notice. Stops the fake media. |
| `MACBAR_PANTALLA_PRUEBA` | any, or `secuencia` | Fakes a second screen: a strip of the primary screen, 140 px down, gets its own bar. With `secuencia` the active bar also switches between the two every few seconds. |
| `MACBAR_REDUCED` | any | Acts as if "Reduce motion" (Windows animation effects off) were set. |
| `MACBAR_RELOJTEST` | `crono` or `pasta` | At start: `crono` starts the stopwatch; `pasta` starts two named timers ("Pasta" 10 min, "Horno" 25 min). |
| `MACBAR_WIDGETS` | widget keys, comma separated | Shows only these desktop widgets and keeps them on top of all windows. With `MACBAR_DEMO=1` the widget paints the wallpaper behind itself, so a screen capture looks like the desktop. Keys: see `src/desk.rs`. |

## Screenshots

These render off screen, save PNG files and exit, unless noted. Use them with `MACBAR_DEMO=1`.

| Variable | Value | What it does |
|---|---|---|
| `MACBAR_WIDGETSHOT` | output folder | Renders every widget × design × allowed size on its real piece of wallpaper. Saves `<widget>_<design>_<size>.png`, `hoja_<widget>.png` per widget and `resumen.png`. Exits. No windows. Works with the session locked. Never reads or writes `widgets.ini`. |
| `MACBAR_WIDGETSHOT_IDIOMA` | language code, e.g. `en` | Language of the widget renders. |
| `MACBAR_WIDGETSHOT_ESTILO` | `tarjeta` or `flotante` | `tarjeta`: card style instead of floating. In the grid pass (`_REJILLA`) the default is card, and `flotante` switches to floating. |
| `MACBAR_WIDGETSHOT_TINTA` | `oscura` | Dark ink (the one for light wallpapers). Uses a plain light background unless `_FONDO=real`. |
| `MACBAR_WIDGETSHOT_FONDO` | `real` or `claro` | `real`: real wallpaper even with dark ink. `claro`: plain light background also with light ink. |
| `MACBAR_WIDGETSHOT_SOLO` | widget keys, comma separated | Only render these widgets, e.g. `tiempo,musica`. |
| `MACBAR_WIDGETSHOT_VACIO` | any | Empty states: nothing playing, no dates, no projects, no forecast, no network in Stocks and News. |
| `MACBAR_WIDGETSHOT_SIN_FOTOS` | any | News items without photos, only the source icons. |
| `MACBAR_WIDGETSHOT_CRUZ` | number `0.0`–`1.0` | Stocks: fake mouse over the big chart at this fraction of the width (crosshair with price and time). |
| `MACBAR_WIDGETSHOT_BOLSA` | symbol, e.g. `AAPL` | Stocks: this symbol in the big chart. |
| `MACBAR_WIDGETSHOT_ESCRITORIO` | any | Renders a clean full desktop instead of each widget. The clock is fixed at 9:41. |
| `MACBAR_WIDGETSHOT_REJILLA` | tag | Renders whole desktops at 100/125/150/175 % with guides that measure gaps and margins. Saves `<name>_<tag>_<scale>.png` and `rejilla_<tag>.txt`. |
| `MACBAR_WIDGETSHOT_GALERIA` | `1` | One PNG per widget (`<key>.png`, first design, default size). The widget gallery sets this itself when it starts a child process. |
| `MACBAR_DOCKSHOT` | output folder | Renders the Dock with demo apps (the ones that come with Windows). Saves `dock_<theme>_<state>.png`, contact sheets (`hoja_dock*.png`), frame strips (`tira_<animation>.png`) and GIFs (`anim_<animation>.gif`). Exits. Never reads or writes `dock.ini`. |
| `MACBAR_DOCKSHOT_IDIOMA` | `en` | Dock renders in English. |
| `MACBAR_PANELSHOT` | output folder | Renders the bar panels (calendar, weather, Wi-Fi, Bluetooth, search), the control center and settings sections, in dark and light. Saves `<panel>_<theme>.png`. Exits. Fetches the weather for the demo location (Madrid), so it uses the network. |
| `MACBAR_PANELSHOT_IDIOMA` | language code, e.g. `en` | Language of the panel renders. |
| `MACBAR_PANELSHOT_BUSCAR` | text | What is typed in the search panel. Default `vis`. |
| `MACBAR_PANELSHOT_ACTUALIZACION` | version string | "About" shows this version as available. Without it, it shows "You have the latest version". |
| `MACBAR_MENUSHOT` | output folder | Renders the app's own menus (dark and light, 1x and 1.5x). Saves `<menu>_<theme>_<scale>.png` and `hoja_menus.png`. Exits. |
| `MACBAR_WELCOMESHOT` | output folder | Renders the install/welcome window (dark and light, 1x and 1.5x) and a contact sheet. Exits. Errors go to `welcomeshot.txt` in that folder. |
| `MACBAR_WELCOMESHOT_IDIOMA` | `en` | Welcome window renders in English. |
| `MACBAR_CARDSHOT` | output folder | Runs inside the normal app. The first time each island card tab is open and still, saves its canvas as `card_<Tab>.raw`: width and height (little-endian, 4 bytes each), then the raw pixels. Does not exit. |
| `MACBAR_NOTE_SHOW` | any | Keeps the note window visible in screen captures (normally excluded). |
| `MACBAR_PICKER_SHOW` | any | Keeps the color picker loupe visible in screen captures (normally excluded). |

## Automatic tests of each panel

"Exits" means the variable runs a self-test and the process ends without starting the bar. The other
rows start the full app and drive it without the mouse.

| Variable | Value | What it does |
|---|---|---|
| `MACBAR_SEARCHTEST` | search query | Writes what the search would find to `%TEMP%\glassbar_search.txt`. Exits. `__teclas` types and deletes "winrar" letter by letter instead. |
| `MACBAR_MISIONTEST` | any | Opens Mission Control, puts a fake mouse over a window at 2.5 s, closes at 4.5 s. Does not move the real mouse or keyboard. Exits. |
| `MACBAR_GALERIATEST` | path to a `.png` | Opens the widget gallery, waits for the previews, captures it to that PNG. Exits. |
| `MACBAR_PHONETEST` | any | Reads the phone link state and which apps have notifications (ids and counts, no content). Writes `%TEMP%\glassbar_phone.txt`. Exits. |
| `MACBAR_AVISOSTEST` | part of an app AUMID | Writes the stored notifications of matching apps to `%TEMP%\glassbar_avisos.txt`. Exits. Reads real notification data: use a test app. |
| `MACBAR_SALIDATEST` | process id | `0`: read only, lists the audio output of each process. Other pid: reads that process's output, sets it to the default device, reads it again and restores it (with `MACBAR_DEMO` set it does not change it). Writes `%TEMP%\glassbar_salida.txt`. Exits. Use a test process. |
| `MACBAR_SETTINGSTEST` | any, or a section | Opens Settings at 2 s. Some values open a section or state: `bolsa`, `bolsa_buscar`, `bolsa_abajo`, `bolsa_arrastre`, `noticias`, `noticias_medio`, `noticias_abajo`, `escritorio`, `perfiles`, `acerca`, `atajos` (see `src/settings_feeds.rs`). |
| `MACBAR_CCTEST` | any | Opens the control center at 3 s. |
| `MACBAR_BTTEST` | `panel`, `aviso_on`, `aviso_off`, `wifi` | At 3 s: opens the Bluetooth panel (`panel` or any other value), shows the island notice for the demo AirPods (`aviso_on` / `aviso_off`), or opens the Wi-Fi panel (`wifi`). |
| `MACBAR_FACETEST` | any | Desktop "double face" test: switches to icons at 4 s and back at 9 s. |
| `MACBAR_HUDTEST` | any | Shows the island notices one after another (copied, color, pomodoro, low battery, volume…), about every 4 s, with fake texts. |
| `MACBAR_BASKETTEST` | any | Shows the drag basket at 2.5 s and fakes a drag with the mouse over it. |
| `MACBAR_CARDTEST` | `1`–`6`, `tab<n>`, or any | Island card test. Any value: opens at 3 s, fakes hover, closes. `2`: timer. `3`: file shelf (adds files from the repo folder). `4`: "Glance" tab and a notice inside the card. `5`: open and still for 20 s (to measure CPU). `6`: call and audio output. `tab<n>`: opens with test message `n` and stays open (see `WM_CARDTEST` in `src/main.rs`). Also logs to `%TEMP%\glassbar_card.log` and counts the mouse as inside the card. |

## Desktop widgets: arrange and resize

These start the full app. Except `MACBAR_SZ_GHOST` with `!`, they do not write `widgets.ini`.
They also write `%TEMP%\glassbar_autofire.txt`.

| Variable | Value | What it does |
|---|---|---|
| `MACBAR_ARRANGE` | anchor and zone, e.g. `izquierda,mitad` | Overrides the saved arrange options and runs "Arrange widgets" at start. Anchors: `top-left`, `top`, `top-right`, `left`, `center`, `right`… Zones: `fit`, `third`, `half`, `full` (Spanish names also work, see `src/desk/arrange/pack.rs`). |
| `MACBAR_ARRANGE_PREVIEW` | `1` | Opens the arrange preview instead of applying it. |
| `MACBAR_ARRANGE_ALT` | number | Which layout option the preview shows first. Default `0`. |
| `MACBAR_DRAGTEST` | `<key>><key>`, e.g. `tiempo>musica` | Drags the first widget onto the second in 0.8 s, holds 2.4 s, drops. |
| `MACBAR_WPROFILE` | `<name>` or `<name>,preview` | Applies the widget profile with that name, or opens its preview. |
| `MACBAR_SZ` | `<size>` or `<key>:<size>,…` | Forces widget sizes. A bare size applies to all widgets. Size keys: see `src/desk.rs`. |
| `MACBAR_SZ_GHOST` | `<key>:<size>`, optional `!` at the end | Shows the resize handle and the ghost outline of that size, as in the middle of a drag. With `!` it also drops after 3 s and really resizes (writes `widgets.ini`). |
| `MACBAR_DIBUJO` | file path | Only for the ignored test `dibujo` in `src/desk/arrange/pack.rs`: also writes the layout rectangles to this file, one line per widget. |

## Dock

| Variable | Value | What it does |
|---|---|---|
| `MACBAR_DOCK` | `1` | Turns the Dock on for testing without changing `dock.ini`. |
| `MACBAR_DOCK_PRUEBA` | `1`, `vista` or `soltar` | Only with `MACBAR_DEMO=1`. `1`: animation run to measure CPU. `vista`: the window preview opens and closes in a loop over the apps with windows (to check for memory or handle leaks). `soltar`: at 2.5 s simulates dragging the file from `_ARCHIVO` over an app and the Recycle Bin and dropping it on the Recycle Bin, and writes the result to `%APPDATA%\glassbar\prueba_soltar.txt`. Use a throwaway file (see `src/dock/mod.rs`). |
| `MACBAR_DOCK_PRUEBA_ARCHIVO` | file path | File used by `MACBAR_DOCK_PRUEBA=soltar`. |
| `MACBAR_DOCK_PRUEBA_EXE` | executable name | With `MACBAR_DOCK_PRUEBA=vista`: only previews windows of this executable. |
| `MACBAR_DOCK_REGISTRO` | file path | Only with `MACBAR_DEMO=1`. Writes one line per painted frame of the Dock and its preview (time, time step, what moves), to measure smoothness. |

## Debugging and logs

These read or write real system data. Do not share their output without checking it first.

| Variable | Value | What it does |
|---|---|---|
| `MACBAR_LOG` | file path | Appends a line each time the bar checks its own visibility (visible, minimized, cloaked). |
| `MACBAR_PROF` | any | Measures how long each desktop widget takes to paint. Every 10 s writes `%TEMP%\glassbar_prof.txt`. |
| `MACBAR_TRAYDUMP` | file path | Writes every tray icon Glassbar knows (exe, tooltip, ids, flags) when the hidden icons list is built. |
| `MACBAR_BTLIST` | file path | Read-only Bluetooth diagnostic: radio state and paired devices as Windows reports them. Writes the file and exits. Changes nothing. |

## Installation and failures

| Variable | Value | What it does |
|---|---|---|
| `MACBAR_INSTALAR_RAIZ` | folder path | Test mode for the per-user install. Install paths go under this folder, and `APPDATA` is set to `<folder>\AppData`. |
| `MACBAR_INSTANCIA` | name | Runs a separate instance with its own single-instance lock, next to an open Glassbar. Skips the welcome/install step and does not touch the autostart entry in the registry. |
| `MACBAR_FALLO_PRUEBA` | any | Panics after 3 s to test the crash relaunch. Only once: the relaunched process (`--tras-fallo`) does not panic again. |

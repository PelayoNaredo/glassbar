# Changelog

All notable changes to Glassbar. The same notes are on the [website](https://glassbar.pages.dev/changelog/) and on each [GitHub release](https://github.com/PelayoNaredo/glassbar/releases).

## 0.13.0 (2026-12-18): Start menu, and a lighter Glassbar

- **Start menu.** Tapping the Windows key alone (or Ctrl+Esc) opens a glass panel with the Dock's pinned apps, the apps you use most, recent files, your account and the power buttons. Start typing to search. Off by default: *Settings → Keyboard shortcuts → Start menu*.
- **Less memory.** Curves, fades and gradients no longer leave memory behind in the graphics driver, and what is freed after a busy moment goes back to Windows.
- **Less work when idle.** Volume, music, network, tray and clipboard wait for Windows' own events instead of checking all the time, and background threads sleep while nothing uses them.
- **Smoother animations.** They follow your display's refresh rate, up to 120 fps. The Launchpad slides its pages on a spring, and you can drag them with the mouse.
- **Faster startup.** The bar shows first; panels, widgets and the Dock load right after.
- **Search in Settings**, with an index of the sections on each page.
- **Sturdier.** Glassbar recovers if the graphics device is lost, and if it ever hangs for more than 20 seconds it brings the Windows taskbar back and restarts. Settings are written in one step, so a crash can't leave them half saved.
- **Fixed:** white fringes around some icons in search and the Launchpad.

## 0.12.0 (2026-12-14): Launchpad, stacks and a lot more

- **Launchpad.** All your apps in a grid, from the first icon of the Dock or by searching `launchpad`. Type to filter, scroll or use the arrows to change page, Enter opens.
- **Smart stacks.** Put several desktop widgets of the same size in one spot (right-click → *Stack with…*, or drop one on another holding Ctrl). Scroll to flip through them, or let the stack show the most useful one for the time of day.
- **Live theme editor.** *Settings → Profiles and themes → Glass*: blur, tint, light edge, corners and shadow, applied as you change them. They travel in exported themes and theme links.
- **Annotated screenshot.** Pick an area, mark it with arrows, boxes, text, pixelation or a marker, then copy, save or pin it on screen. Search `annotate`.
- **Glassbar's own Alt+Tab** with live thumbnails, and Alt + the key above Tab for windows of the same app. Off by default: *Settings → Keyboard shortcuts → Alt+Tab*.
- **Minimize effect** into the Dock icon: Scale or Genie, in *Settings → Dock*. Off by default.
- **First-run assistant.** After install, three short steps: desktop widgets, the Dock, and whether to hide the Windows taskbar.
- **Mission Control** with every window in view and the virtual desktops on top, and a **widget gallery** with a live preview of each widget.
- **New widgets:** sticky notes, links and folders, habits with a daily streak, batteries of all your devices, network with public IP and a speed test, screen time per app, GitHub pull requests, issues and CI, analog and flip clocks, and quote of the day. You can also make your own widget from a script or a URL.
- **Search:** open windows and browser tabs, Chromium bookmarks, Wikipedia definitions, Everything, time zones and currencies, processes, listening ports, Docker and WSL containers, cleanup, a quick look preview on the right, Ctrl+K for result actions, your own keywords, and it learns what you pick.
- **Dock:** folders, alignment, separators, smart hiding, jump lists, a Trash that shows and undoes the last deletion, free size by dragging, pinning files and websites, and it follows the mouse across displays.
- **Island:** Windows notifications, synced lyrics, meeting reminders with *Join*, alerts when an AI assistant finishes or needs permission, choose which alerts show (with a history), position, shape and border, optional sounds, screen recording and printing in progress.
- **Bar:** network speed, CPU and memory, power mode, night light and VPN, keyboard language, virtual desktop, separators, the active window's title, a second clock, scripts in the bar (xbar style), automatic hiding, and a shadow that can take the accent colour.
- **Windows:** Alt+drag to move and resize, hot corners, window layouts per set of displays, rounded corners for old apps, always on top and transparency from the app menu.
- **Weather:** UV index, air quality, and rain starting or stopping in the next two hours.
- **Your setup:** global keyboard shortcuts, automations (when something happens, do something, including at sunrise and sunset), focus mode that switches to a profile, Control Center modules you can hide, animation speed, interface font, simple mode, portable mode, export and import of all settings, and `config.ini` grouped by section.
- **More:** translations to Portuguese, French, German, Chinese and Japanese, a theme gallery on the website, a beta channel for updates, an encrypted clipboard history, text snippets that expand in any app, quick translation of copied text, DDC/CI brightness for external monitors, and a `glassbar timer/notify/profile` command line.
## 0.11.0 (2026-12-11): Every display, every edge

- **A menu bar on every display.** Each display gets its own bar, like on macOS. The bar on the display you're working on is the active one; the others dim. Panels, menus and the calendar open on the bar you click. Turn it off, or choose how much the other bars dim, in *Settings → General → Displays*.
- **Choose where the bar and the Dock go.** Put the main bar and the Dock on any display. If that display is unplugged, they move to the main one and come back when you reconnect it. A full-screen video on another display no longer hides the bar.
- **Dock on the left or right.** *Settings → Dock → Position on screen*: Left, Bottom or Right. On the sides the icons stack vertically with the same magnification, bounce and drag to reorder, and the Dock keeps its edge free of maximized windows.
- **More Dock options.** Magnification size (small, medium, large), indicators for open apps, and whether apps bounce while they open.
- **Codex, Gemini and OpenCode in the bar.** Next to Claude, each assistant shows up only while its app or CLI is running. Codex shows its weekly or 5-hour usage, OpenCode today's tokens. All of it is configurable in *Settings → Menu bar*.
- **Clock options.** 24-hour or 12-hour time, and the full date, just the day, or no date.
- Fixes: sturdier update checks, widgets per desktop restored on reopen, the News icon, and labels that got cut off.

## 0.10.0 (2026-12-10): Updates, built in

- **Glassbar checks for updates.** Once a day, the installed copy asks GitHub for the latest release. When there's a new one, the island tells you once, and *Settings → About* shows an **Install update** button.
- **Nothing installs on its own.** Glassbar only updates when you click the button. It downloads `glassbar.exe` from this repository's releases, checks its size and SHA-256 against what GitHub publishes, then closes the bar, swaps the file and opens it again. Your settings and start-with-Windows choice stay as they were.
- **You can turn it off** in *Settings → About*, or check by hand with **Check now**.
- Copies you run without installing, and builds from source, never check.

## 0.9.0 (2026-12-10): Your menu bar, your way

- **Choose what the menu bar shows.** The new *Settings → Menu bar* section has a switch for each item. You can also move items up or down, or to the other side of the bar. The center stays for the island.
- **Battery percentage at a glance**: icon only, icon and %, or % only.
- **Drag a widget to the trash.** A trash target appears at the bottom of the screen while you drag. If you turn the widget back on, it returns to where it was.
- **Different widgets on each virtual desktop**, if you want them. Each desktop remembers its own set.
- **Glassbar installs itself.** Running `glassbar.exe` offers to install or just try it. A newer version offers to update, and you can uninstall from Windows Settings.
- **Calmer numbers** in the System widget: values update at most every 2 s, and only the digits that change roll.
- **Smoother everywhere**: no more brief flickers in the Dock, window previews, bar, island, panels or widgets. The weather curve's high no longer overlaps the sunrise and sunset times.

## 0.8.0 (2026-12-05): Glassbar, new menus and a calmer Dock

- **macbar is now Glassbar.** Settings move over by themselves the first time it starts, and the old folder stays as a backup.
- **New right-click menus** everywhere (bar, widgets, Dock, file shelf): drawn by Glassbar in its own glass, in light and dark, with full keyboard control and submenus that stay open while you move into them.
- **Dock**: hold a file over an open app and its window comes to the front. Store apps such as Claude group with their pinned icon. Icons shrink to fit when there are many apps.
- **Dock**: an app asking for attention hops once instead of endlessly, and with auto-hide the Dock comes out to show it. The **Transparent** style no longer has a shadow behind it.
- **Dock fixes**: a double click no longer opens an app twice, and the transparent area above the Dock no longer catches clicks meant for maximized windows. «Open new window» works for Store and web apps, and names follow the language without a restart.
- **Island**: it never covers the icons on the right, long titles end in «…», and the card no longer closes by itself on the Call and Audio tabs.
- **Reduced motion**: with Windows animation effects off, the bar, island, panels and control center only fade.
- The clock changes minute on time, Esc gives focus back to your app, and text stays sharp after a display scale change.

## 0.7.0 (2026-11-29): The Dock, automatic brightness and Arrange

- **Dock**: pinned and open apps at the bottom of the screen, with glass that refracts the wallpaper, magnification, a bounce on launch and auto-hide. It can hide the Windows taskbar and give it back when you quit.
- **Live window previews** in the Dock: rest the pointer on an open app to see each of its windows, click one to bring it to the front or close it from the card.
- **Drop files on the Dock**: on an app to open them with it, on the Recycle Bin to move them there.
- Two Dock styles, **Glass** and **Transparent**, and animations timed to the display's refresh.
- **Automatic brightness** that follows the sun where you are and learns from your manual changes (laptop screens).
- **Arrange widgets**: a tidy grid layout without overlaps, a preview with alternatives, pinning, undo, a magnet to the grid and a new layout when the screen changes.
- Drop a widget on another and they swap places. **Widget layouts** save whole desktops; six come built in.
- A symmetrical grid in whole pixels: equal gaps everywhere and sizes that add up.
- **News** with photos and **Stocks** with market status, day range, crosshair, price alerts and a ticker.
- **Memory**: one Direct2D factory for the whole program, from about 430 MB down to about 200–230 MB private.
- Feed downloads are checked against the IP actually connected (safe against DNS rebinding), and redirects only go to public addresses.

## 0.6.0 (2026-11-23): Seven widget sizes, Bluetooth, Stocks and News settings

- **Widget sizes**: seven fixed sizes (Small, Medium, Strip, Tall, Large, Column, Extra large) with a size menu and a resize handle that snaps.
- Every widget and every alternative design now adapts its content to each size.
- **Stocks and News settings**: find a company by name, choose topics, add your own RSS or Atom feeds, mute words and hide outlets.
- **Bluetooth** in the bar: icon, devices panel and an island notice when a device connects.
- Off-screen rendering to check every widget at every size, plus layout fixes.

## 0.5.0 (2026-11-22): Two desktop faces, new widgets and alternative designs

- **Two desktop faces**: one for widgets, one for your icons. Double-click the desktop or press Win+Alt+W.
- New widgets: **Visualizer**, **Photos**, **World clock**, **To-do**, **Countdown**, **News** (RSS) and **Stocks**.
- Three rounds of **alternative designs** per widget, including Vinyl, Poster, Polaroid, Radial, Cassette and Eye.
- Glass that refracts the background, used where it helps reading.
- The island shows **calls** (with mute), **audio output**, **downloads** and **time to full charge**.
- A Settings window with every option in one System Settings-style panel; Glassbar’s tray icon opens it.
- A shorter right-click menu on the bar.

## 0.4.0 (2026-11-20): The island card, the shelf and quick tools

- **Island card**: click the island and it grows into a card with big artwork, a draggable progress bar, ±15 s and keyboard controls.
- Card tabs for the **timer** and **Pomodoro**, a **file shelf** with drag and drop, and **Glance**.
- Shelf actions: ZIP, convert images to PNG or JPG, and **copy text from an image** with Windows OCR.
- **Shake the mouse while dragging files** to get a drop basket by the cursor.
- **Caffeine**, **Pomodoro**, **colour picker** and developer utilities in search, which now works like Raycast.
- **Profiles and themes**, an audio mixer and the option to put the bar at the bottom.
- A floating **quick note** hidden from screenshots and screen sharing.
- Gestures on the island, an optional solid bar and a high-CPU notice.
- Generated passwords and private clipboard items stay out of clipboard history.

## 0.3.0 (2026-11-19): English interface and steadier recovery

- The interface is available in **English** when Windows is in English.
- Dark text on light backgrounds where needed.
- Glassbar relaunches itself after a crash.

## 0.2.1 (2026-11-18): Phone widget

- **Phone widget** for Phone Link: battery, latest photos and mirrored notifications.
- Glassbar’s own icon among the hidden tray icons.
- Projects widget: `.git/config` files with a BOM are read correctly.

## 0.2.0 (2026-11-18): Desktop widgets and search

- **Desktop widgets** drawn on the GPU: Calendar, Weather, Music, System, Storage and Projects.
- Glassbar’s own **search** for apps, files, settings, maths and the web.
- Cascading entrance animations in panels.
- **Demo mode** (`MACBAR_DEMO=1`) replaces personal data with placeholders for screenshots.

## 0.1.1 (2026-11-18): Sleep and resume fix

- The bar keeps its reserved space after sleep: AppBar requests go straight to Explorer.

## 0.1.0 (2026-11-18): First release

- A macOS-style menu bar for Windows 11 that reserves its space like the taskbar.
- The menu bar with the active app’s menu, the island with now playing, Control Center, Wi‑Fi, weather and calendar panels, and tray icons.
- Clipboard items marked private by password managers are never read or shown.

---
route: macos-menu-bar-windows
order: 1
navKey: menubar
h1: A macOS-style menu bar for Windows 11
metaTitle: macOS-style menu bar for Windows 11 · native, free and open source · Glassbar
description: A native macOS-style menu bar for Windows 11. Glassbar reserves its space like the taskbar, names the active app with its own menu, and adds Wi‑Fi, Bluetooth, weather, calendar, search and a Control Center.
kicker: Menu bar
lead: A translucent bar across the top of the screen with the active app on the left, an island in the middle and your status on the right. It reserves its own space, so maximised windows never cover it.
demo: menubar
demoCaption: Open the app’s menu, then move the pointer to the battery or your name. The menus hop, like on macOS.
shots:
  - file: glassbar-menu-bar-windows-11.png
    alt: Glassbar menu bar across the top of Windows 11 with the active app, the island, search, Wi‑Fi, weather and clock
    caption: The bar on a 4K display.
  - file: glassbar-control-center-dark.png
    alt: Glassbar Control Center in dark mode with Wi‑Fi, Bluetooth, dark mode and mute toggles, brightness and volume sliders, CPU, RAM and disk
    caption: Control Center (dark).
  - file: glassbar-control-center-light.png
    alt: Glassbar Control Center on light glass, which it uses when Windows is in light mode
    caption: Control Center (light).
  - file: glassbar-wifi-panel.png
    alt: Glassbar Wi‑Fi panel listing nearby networks with signal strength and one-click connect
    caption: Wi‑Fi panel.
  - file: glassbar-weather-panel-en.png
    alt: Glassbar weather panel with current conditions, hourly forecast and six-day forecast from Open-Meteo
    caption: Weather panel.
  - file: glassbar-calendar-panel-en.png
    alt: Glassbar clock panel with a month calendar and quick timer buttons
    caption: Calendar and quick timer.
  - file: glassbar-search.png
    alt: Glassbar search panel with apps, settings, files and web results
    caption: Search.
faq:
  - q: Will maximised windows go under the bar?
    a: No. Glassbar registers as an AppBar, the same mechanism the taskbar uses, so Windows keeps that strip free. It recovers its space after sleep, lock, DPI changes and Explorer restarts.
  - q: Can the bar go at the bottom?
    a: Yes. In Settings, under General, set Bar position to Top or Bottom. You can also turn off the solid look it takes over maximised windows, and hide the Bluetooth icon.
  - q: Does it show the menus of the app I am using?
    a: It shows the app’s name, and clicking it opens a menu that acts on that app. It does not copy each program’s own File and Edit menus, which stay inside their windows.
---

## The app you are using

The left side shows the Windows logo and, in bold, the name of the active app. Click the name for a menu that acts on that app: show it in File Explorer, open another window, hide it, hide the others, show everything again or quit it. Open any menu on the bar and move the pointer sideways: the next one opens on its own, the way menus work on macOS. The battery and your name on the right have menus too, for battery saver, power and sleep, your account, locking and signing out.

## Everything on the right

- **Search** opens a box for apps, files, settings, maths, unit conversion, timers and commands.
- **Wi‑Fi** lists nearby networks with signal strength and connects to saved ones in one click.
- **Bluetooth** shows the radio switch and paired devices with type, status and battery.
- **Weather** from Open‑Meteo, no API key: current conditions, hourly and six-day forecast with animated icons.
- **Clock** opens a month calendar and quick timers.
- **Tray icons** collapse into a tidy drop-down, with a dot when one wants attention.

Clicking the Windows logo opens the **Control Center**: Wi‑Fi, Bluetooth, dark mode and mute, brightness and volume (with volume per app), CPU, memory and disk, and lock, sleep, restart and shut down. On laptop screens, the **A** next to brightness turns on automatic brightness: it follows the height of the sun where you are and learns from the changes you make by hand.

## It gets out of the way

When a window is maximised, the bar turns solid and joins it. With a fullscreen game, video or F11 page, the bar hides and comes back afterwards. The bar is drawn with Direct2D and DirectWrite, is per-monitor DPI aware, and does not redraw unless something changes.

---
route: macos-menu-bar-windows
order: 1
navKey: menubar
h1: A macOS menu bar for Windows 11
metaTitle: macOS menu bar for Windows 11 · global app menus, native and free · macbar
description: Get a real macOS-style menu bar on Windows 11. macbar reserves its space like the taskbar, shows the active app’s menus, and adds Wi‑Fi, Bluetooth, weather, calendar and search panels.
kicker: Menu bar
lead: A translucent bar across the top of the screen with the active app’s menus on the left and your status on the right. It reserves its own space, so maximised windows never cover it.
demo: menubar
demoCaption: Open a menu, then move across the others. They hop like on a Mac.
shots:
  - file: macbar-menu-bar-windows-11.png
    alt: macbar menu bar across the top of Windows 11 with app menus, the Dynamic Island, search, Wi‑Fi, weather and clock
    caption: The bar on a 4K display.
  - file: macbar-control-center-dark.png
    alt: macbar Control Center in dark mode with Wi‑Fi, Bluetooth, dark mode and mute toggles, brightness and volume sliders, CPU, RAM and disk
    caption: Control Center (dark).
  - file: macbar-control-center-light.png
    alt: macbar Control Center on light glass, which it uses when Windows is in light mode
    caption: Control Center (light).
  - file: macbar-wifi-panel.png
    alt: macbar Wi‑Fi panel listing nearby networks with signal strength and one-click connect
    caption: Wi‑Fi panel.
  - file: macbar-weather-panel-en.png
    alt: macbar weather panel with current conditions, hourly forecast and six-day forecast from Open-Meteo
    caption: Weather panel.
  - file: macbar-calendar-panel-en.png
    alt: macbar clock panel with a month calendar and quick timer buttons
    caption: Calendar and quick timer.
  - file: macbar-search.png
    alt: macbar search panel with apps, settings, files and web results
    caption: Search.
faq:
  - q: Will maximised windows go under the bar?
    a: No. macbar registers as an AppBar, the same mechanism the taskbar uses, so Windows keeps that strip free. It recovers its space after sleep, lock, DPI changes and Explorer restarts.
  - q: Can the bar go at the bottom?
    a: Yes. Settings lets you put it at the top or bottom, make it solid, and choose which icons appear.
---

## Global menus

The left side shows the menus of whichever window is active: File, Edit, View, Go, Window and Help. They act on that window, so Close, Minimise or Full screen do what you expect. Open one and move the pointer sideways: the next menu opens on its own, the way menu bars work on a Mac.

## Everything on the right

- **Search** opens a Spotlight-like box for apps, files, settings, maths, unit conversion, timers and commands.
- **Wi‑Fi** lists nearby networks with signal strength and connects to saved ones in one click.
- **Bluetooth** shows the radio switch and paired devices with type, status and battery.
- **Weather** from Open‑Meteo, no API key: current conditions, hourly and six-day forecast with animated icons.
- **Clock** opens a month calendar and quick timers.
- **Tray icons** collapse into a tidy drop-down, with a blue dot when one wants attention.

Clicking the logo opens the **Control Center**: Wi‑Fi, Bluetooth, dark mode, brightness with automatic brightness that follows the sun and learns your changes, volume, CPU and memory.

## It gets out of the way

When a window is maximised, the bar turns solid and joins it. With a fullscreen game, video or F11 page, the bar hides and comes back afterwards. The bar is drawn with Direct2D and DirectWrite, is per-monitor DPI aware, and does not redraw unless something changes.

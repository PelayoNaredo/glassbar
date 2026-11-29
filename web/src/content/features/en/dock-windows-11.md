---
route: dock-windows-11
order: 5
navKey: dock
h1: A macOS-style Dock for Windows 11
metaTitle: macOS-style Dock for Windows 11 with a glass look and magnification · Glassbar
description: Glassbar includes a native macOS Tahoe-style Dock for Windows 11 with a refractive glass look, magnification, bounce on launch, auto-hide and pinned apps. It can replace the taskbar.
kicker: Dock
lead: Pinned and open apps at the bottom of the screen, in glass that bends the wallpaper behind it. It can sit next to the taskbar or replace it.
demo: dock
demoCaption: Move the pointer along the Dock, click an icon, try auto-hide.
shots:
  - file: glassbar-dock-dark.png
    alt: Glassbar Dock on Windows 11, a glass slab with File Explorer, Terminal, Microsoft Store with a badge, Notepad, Calculator, Settings, Paint, Photos and the Recycle Bin
    caption: The Dock at rest.
  - file: glassbar-dock-magnified.png
    alt: Glassbar Dock magnifying the icon under the pointer and showing its name in a capsule
    caption: Magnification and the app name.
  - file: glassbar-dock-light.png
    alt: Glassbar Dock with light glass for Windows light mode
    caption: Light glass.
  - file: glassbar-desktop-widgets.png
    alt: Windows 11 desktop with the Glassbar menu bar at the top and desktop widgets for system, music, phone, calendar, projects, weather and storage
    caption: The bar and widgets the Dock sits under.
faq:
  - q: Is the Dock on by default?
    a: No. Turn it on in Settings under Dock. It reads your taskbar pins the first time, so the same apps show up.
  - q: Can I hide the Windows taskbar and use only the Dock?
    a: Yes. Set the Windows taskbar to auto-hide and turn on the Dock. The Dock reserves its own space so maximised windows stop above it, unless you also set it to auto-hide.
---

## Pinned, open and the bin

The Dock shows your pinned apps first (taken from the Windows taskbar the first time you turn it on), then apps that are open but not pinned after a thin separator, and the Recycle Bin at the end. Icons come straight from the Windows shell at the exact size they are drawn, so they stay sharp on any display scale.

## How it behaves

- **Click** opens the app. If it is already open, it comes to the front; if it is already in front, it minimises. With several windows, each click moves to the next one.
- **Middle-click** opens another window. **Right-click** lists its windows and lets you pin, unpin or close.
- **Drag** to reorder pinned apps; the gap opens under the pointer as you move.
- **Badges** show pending notifications from the Windows notification centre.

## Motion

Magnification follows a bell curve around the pointer, growing the icon underneath by about 40% and reaching two and a half icons to each side. It springs in and out with a barely visible overshoot. Apps bounce when they launch and when a window asks for attention. Auto-hide slides the Dock away with an ease-in-out curve and brings it back when the pointer reaches the bottom edge.

All of that respects Windows’ *Animation effects* setting: with it off, there is no magnification and nothing bounces.

## Real glass

The plate is real glass, not a flat blur. It refracts the wallpaper behind it, has a thin specular edge on top and takes a light or dark tint from your theme. Like the rest of Glassbar it paints only while something moves; at rest the Dock costs nothing.

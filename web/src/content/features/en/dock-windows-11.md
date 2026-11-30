---
route: dock-windows-11
order: 5
navKey: dock
h1: A macOS-style Dock for Windows 11
metaTitle: macOS-style Dock for Windows 11 with live window previews · Glassbar
description: Glassbar adds a macOS-style Dock to Windows 11 with live window previews, drag and drop onto apps and the Recycle Bin, glass or transparent styles, magnification and auto-hide. It can hide the taskbar.
kicker: Dock
lead: Pinned and open apps at the bottom of the screen. Rest the pointer on one to see its windows live, drop files on it, and choose glass or a transparent look. It can sit next to the taskbar or hide it.
demo: dock
demoCaption: Rest the pointer on an app with a dot, drag the file onto an icon, switch the style.
shots:
  - file: glassbar-dock-dark.png
    alt: Glassbar Dock on Windows 11, a glass slab with File Explorer, Terminal, Microsoft Store with a badge, Notepad, Calculator, Settings, Paint, Photos and the Recycle Bin
    caption: The Dock at rest.
  - file: glassbar-dock-magnified.png
    alt: Glassbar Dock magnifying the icon under the pointer and showing its name in a capsule
    caption: Magnification and the app name.
  - file: glassbar-dock-drop-open.png
    alt: A file dragged over Notepad in the Glassbar Dock, with a glass well behind the icon and the capsule Open with Notepad
    caption: Dropping a file on an app.
  - file: glassbar-dock-drop-trash.png
    alt: A file dragged over the Recycle Bin in the Glassbar Dock with the capsule Move to Trash
    caption: Dropping a file on the Recycle Bin.
  - file: glassbar-dock-light.png
    alt: Glassbar Dock with light glass, used when Windows is in light mode
    caption: Light glass, when Windows is in light mode.
faq:
  - q: Is the Dock on by default?
    a: No. Turn it on in Settings, under Dock. The first time, it reads your taskbar pins, so the same apps show up.
  - q: Can I hide the Windows taskbar and use only the Dock?
    a: Yes. Turn on Hide the Windows taskbar in the Dock settings. Glassbar sets the taskbar to auto-hide and keeps it out of the way, and gives it back when you turn the option off or quit Glassbar. Unless the Dock itself auto-hides, it reserves its own space, so maximised windows stop above it.
  - q: What happens to a file I drop on the Recycle Bin?
    a: It goes to the Recycle Bin through the normal Windows file operation, so you can restore it from there. Windows asks first if a file is too big for the bin.
---

## Pinned, open and the bin

The Dock shows your pinned apps first (taken from the Windows taskbar the first time you turn it on), then apps that are open but not pinned after a thin separator, and the Recycle Bin at the end. Icons come straight from the Windows shell at the size they are drawn, so they stay sharp at any display scale.

## Live window previews

Rest the pointer on an open app for a moment and a glass card rises above it with a live thumbnail of each of its windows and their titles. The thumbnails are composed by Windows itself, so they keep moving while you look and cost the Dock nothing to draw. Click one to bring that window to the front, restoring it if it was minimised. Hover a thumbnail and a × appears to close it; a middle-click does the same. Move along the Dock and the card glides to the next app instead of closing.

## Drop files on it

Drag files from anywhere onto a Dock icon and the capsule above it says **Open with** and the app's name; let go and the app opens them. Hold them over an open app for a moment and its window comes to the front, so you can drop straight into it. Drop them on the Recycle Bin and they are moved there, the same way Explorer does it.

## How it behaves

- **Click** opens the app. If it is already open, it comes to the front; if it is already in front, it minimises. With several windows, each click moves to the next one.
- **Middle-click** opens another window. **Right-click** lists its windows and lets you pin, unpin or close.
- **Drag** to reorder pinned apps; the gap opens under the pointer as you move.
- **Badges** show pending notifications from the Windows notification centre.

## Glass or transparent

**Glass** is a slab that refracts the wallpaper behind it, with a thin bright edge on top and a light or dark tint that follows Windows. **Transparent** drops the slab and its shadow: the icons sit straight on the desktop with only a faint contact shadow under each one, and a soft halo keeps the dots and separators readable on any wallpaper. Switching between them is a quick cross-fade.

## Motion

Magnification follows a bell curve around the pointer, growing the icon underneath by about 40% and reaching two and a half icons to each side, with springs that settle without wobbling. Apps bounce when they launch; an app that wants attention hops three times, a third of an icon high, and then its dot stays marked. Auto-hide slides the Dock away and brings it back when the pointer reaches the bottom edge.

Every frame is timed to your display's refresh: while something moves, the Dock waits for the screen's vertical blank and draws on it, on every refresh of a 60 Hz panel, every second one at 120 to 165 Hz and every fourth at 240 Hz. When nothing moves, it draws nothing. All of it respects Windows' *Animation effects* setting: with it off, there is no magnification and nothing bounces.

# Roadmap

Ideas that are not in Glassbar yet, grouped by area. Nothing here is promised or scheduled. If you want to
work on one, open an issue first so we can agree on the approach, then see [CONTRIBUTING.md](CONTRIBUTING.md).

Size: **S** a few days · **M** one or two weeks · **L** more, or needs its own design first.

## Needs testing on real hardware

These are built and covered by unit tests and offscreen renders, but they touch the keyboard, windows or
screens in ways that can only be checked on a real desktop. Reports are very welcome.

- Glassbar's own **Alt+Tab** (off by default): key handling, falling back to Windows' Alt+Tab with an
  elevated app in front, live thumbnails, several monitors and mixed DPI.
- **Minimize effect** (Scale / Genie, off by default): whether the DWM thumbnail shows in the overlay, start
  position for snapped windows, smoothness, several monitors.
- **Annotated screenshot**: real capture on several monitors with different DPI, keyboard before the first
  click, IME input, pinned window, performance at 4K.
- **Launchpad**: focus and keyboard, the Dock click, real Start menu apps.
- **Smart stacks**: wheel and Ctrl+drop on real widgets.
- **Live theme editor**: live repaint of open windows and the real Windows blur.
- Alt+drag, window layouts, hot corners, Everything search, snippet expansion, DDC/CI brightness on external
  monitors, the `glassbar timer/notify/profile` commands against a running bar, portable mode.

## Menu bar

- **Real app menus** read through UI Automation for apps that have them (Office, VS Code…). L

## Island and card

- **Parcel and flight tracking** by pasting a number. L (needs a provider)
- **Live sports scores** for a chosen team. M (no free keyless API found yet)
- **Recognize the song playing** from system audio. L
- **Haptic feedback** on precision touchpads (sounds already exist). Windows has no public API for it.

## Shelf and basket

- **More file actions:** remove background, merge PDFs. Needs libraries that are not in the project yet.
- **Text snippets** that can be dragged from the shelf into any app (today they expand by keyword).
- **Local AirDrop:** send a file to another PC running Glassbar on the same network. L

## Dock

- **Progress on the icon** (downloads, exports) like `ITaskbarList3` shows on the taskbar. Windows doesn't
  expose other apps' progress, so this needs another approach. M
- **Move a window to another desktop** from the preview. No public API.
- **Middle click** for a new window and **wheel** to cycle windows, without clashing with Dock gestures. S
- **Restore effect** (the reverse of the minimize effect). Needs a way to hide another app's window while
  it animates.

## Windows and desktops

- **Different wallpaper per virtual desktop** and the desktop name in the bar. Depends on an undocumented
  COM interface that changes between Windows builds. S
- **Simple Stage Manager:** groups of windows on one side. L

## Widgets

- **Contacts, mail and events** from Windows accounts. M
- **Calendar with real agendas** (Google, Outlook, iCal URL). M
- **Home Assistant:** lights and sensors. M
- **Unread mail** (IMAP or OAuth). M
- **Widgets above windows** on a shortcut, like the old Dashboard. M
- **Connected tasks:** Microsoft To Do, Todoist or a Markdown file. M
- **Read later** in News, with an optional AI summary (bring your own provider). M
- **Screensaver** with clock, photos and widgets (a separate `.scr`). M

## System

- **Screen recording** to GIF with trimming. L
- **Shortcut sheet:** hold Win to see the active app's shortcuts. M

## Phone

- **KDE Connect** support for people without Phone Link (and for iPhone). Needs TLS through SChannel. L
- **Reply to phone notifications** from the island. M
- **Shared clipboard** between PC and phone. L
- **Control the phone's music** and ring it to find it. M
- **Send a file to the phone** by dropping it on the widget. S

## Personalization

- **Interface sounds**, optional and subtle. S

## Quality and reach

- **Code signing** to remove the SmartScreen warning. S (costs money)
- **Microsoft Store** package (MSIX). M
- **Native ARM64** build. S
- **Windows 10:** test and document what works. M
- **Accessibility:** names for screen readers, high contrast, everything by keyboard. L
- **Opt-in anonymous crash reports.** M (needs a server)
- **Image tests in CI** for the panels (the offscreen renders already exist; the runner needs Direct2D). M
- **Comparisons** with MyDockFinder, Droptop, YASB and Seelen UI, written after actually trying them. S

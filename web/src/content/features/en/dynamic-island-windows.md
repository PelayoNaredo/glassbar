---
route: dynamic-island-windows
order: 2
navKey: island
h1: A dynamic island for Windows 11
metaTitle: A dynamic island for Windows 11 · music, timers and notices · Glassbar
description: Glassbar puts a dynamic island in the middle of your Windows 11 menu bar. Now playing with a live equalizer, timers and Pomodoro, volume, call and download notices, a file shelf and a card that opens on click.
kicker: Island
lead: A small pill in the middle of the bar that shows what is happening right now, and grows into a card when you click it.
demo: island
demoCaption: Click the island to open the card. Play, pause and skip work.
shots:
  - file: glassbar-dynamic-island-now-playing.png
    alt: The Glassbar island on Windows 11 showing the now-playing pill with album art and a live equalizer
    caption: The pill while music plays.
  - file: glassbar-island-card-music.png
    alt: Glassbar island card with big album art, a draggable progress bar, 15-second jumps and media controls
    caption: The music card.
  - file: glassbar-island-card-timer.png
    alt: Glassbar island card with a large timer ring, +1 min, pause and stop buttons
    caption: Timer and Pomodoro.
  - file: glassbar-island-card-shelf.png
    alt: Glassbar island card shelf holding dropped files that can be opened, shared or dragged out
    caption: The file shelf.
faq:
  - q: Which music apps does the island work with?
    a: Any app that reports to Windows media sessions, which includes Spotify, YouTube Music in the browser, the Media Player app and most browsers playing video.
  - q: Can a click on the island pause music instead of opening the card?
    a: Yes. Set tarjeta_clic = pausar in %APPDATA%\glassbar\config.ini, or middle-click the island at any time to play or pause.
---

## What it shows

The island lives in the centre of the Glassbar menu bar and changes shape for whatever matters at that moment. With music playing it shows the album art, a live equalizer and the progress of the track, tinted with the artwork’s colours. Start a timer from search (type `25 min`) and the countdown takes over. Change the volume or brightness and a slim bar shows the new level.

It also reacts to calls (with a mute button), downloads in progress, time left until the battery is full, Wi‑Fi and Bluetooth connections, the camera or microphone being in use, low battery, a nearly full disk and sustained high CPU. In Settings you can set the CPU threshold or turn that notice off, turn off Bluetooth notices, and presentation mode (type `present` in search) silences them all.

## The card

Click the island and it widens, drops down and becomes a card. The album art or the timer ring travels from the pill to its place in one piece, then everything shrinks back when the pointer leaves, when you click outside or when you press Esc.

- **Music**: large artwork, the title on two lines, a progress bar you can drag and ±15 second jumps when the player allows seeking.
- **Timer and Pomodoro**: a big ring with rolling digits, +1 minute, pause, stop, skip phase and today’s focus blocks.
- **Audio**: pick the output device, volume and mute.
- **Shelf**: drop files on the island to keep them around. Open, share, drag out, compress to ZIP, convert images to PNG or JPG, or copy text from an image with Windows OCR.
- **Glance** (optional): clock, weather, battery and shortcuts when nothing else is going on.

Keyboard: `Space` plays or pauses, `←` and `→` jump 5 seconds, `↑` and `↓` change the volume, `Esc` closes.

## Light on resources

The island is drawn with Direct2D and only animates while something changes. Springs drive the motion, and if you turn off *Animation effects* in Windows the card fades instead of bouncing.

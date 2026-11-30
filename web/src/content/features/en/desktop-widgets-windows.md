---
route: desktop-widgets-windows
order: 4
navKey: widgets
h1: Desktop widgets for Windows 11, drawn on the GPU
metaTitle: Desktop widgets for Windows 11 · calendar, weather, stocks, news · Glassbar
description: Animated desktop widgets for Windows 11 drawn with Direct2D on the GPU. Calendar, weather, music, system, storage, clocks, to-do, stocks and news on a symmetrical grid, with Arrange and ready-made widget layouts.
kicker: Widgets
lead: Big, animated widgets that live on the desktop under your windows. They sit on a grid with equal gaps, come in seven sizes and pause when nothing can see them.
demo: widgets
demoCaption: Drag a widget onto another to swap them, change a size, then press Arrange.
shots:
  - file: glassbar-desktop-widgets-en.png
    alt: Glassbar desktop widgets on Windows 11 with system rings, music, phone, calendar, projects, weather curve and storage
    caption: A full desktop of widgets, rendered by the app (demo data).
  - file: glassbar-widget-weather.png
    alt: Glassbar weather widget, medium size, with the temperature and the next hours
    caption: Weather.
  - file: glassbar-widget-music.png
    alt: Glassbar music widget with the album cover, title and controls
    caption: Music.
  - file: glassbar-widget-calendar.png
    alt: Glassbar calendar widget with the month, today highlighted and focus timer buttons
    caption: Calendar.
  - file: glassbar-widget-stocks.png
    alt: Glassbar stocks widget with an intraday chart and a watch list (sample data)
    caption: Stocks.
  - file: glassbar-phone-widget.png
    alt: Glassbar phone widget for Phone Link with battery, latest photos and mirrored notifications
    caption: The Phone Link widget.
faq:
  - q: Do widgets slow down my PC?
    a: No. They render with Direct2D and DirectComposition on the GPU, and pause entirely while windows cover the desktop.
  - q: Can I keep my desktop icons?
    a: Yes. Glassbar has two desktop faces, one for widgets and one for icons. Double-click an empty spot or press Win+Alt+W to switch.
---

## The widgets

**Calendar** with timers and day details. **Weather** from Open‑Meteo with an animated hourly curve, sunrise and sunset and a six-day forecast. **Music** with artwork, a seekable timeline and your real YouTube Music queue. **System** with live CPU, memory and network graphs and the apps using the most. **Storage** with your drives and the Recycle Bin. **Projects** with local Git repositories and your GitHub repos. **Phone** for Phone Link, with battery, recent photos and mirrored notifications.

There is also a **World clock**, a **To-do** list and a **Countdown** you edit in place, a **Visualizer** for whatever is playing, a **Photos** frame, **News** from Google News topics or your own RSS and Atom feeds (with photos), and **Stocks** with an intraday chart, the day’s range and alerts.

## Sizes and designs

Every widget comes in up to seven sizes: Small, Medium, Strip, Tall, Large, Column and Extra large, from one cell to four by two. Most widgets lay their content out again for each size. Drag the corner handle and it snaps to the nearest size. Many widgets also have alternative designs, such as Weather *Sky*, Music *Vinyl* or *Cassette*, and Storage *Tubes*. All widgets either float without a background or sit on glass cards, one setting for the whole desktop.

## A symmetrical grid

Widgets sit on one grid with the same gap everywhere, horizontally and vertically, worked out in whole pixels for your display scale. Sizes add up: a Large widget is exactly two Small ones stacked with their gap, and a Strip is four in a row. Drag a widget and the magnet drops it on the grid; drop it on another and they swap places.

**Arrange** sorts everything into a tidy block, shows a preview with alternatives before anything moves, leaves pinned widgets where they are and can be undone. When you plug in another screen or change resolution, widgets find a new place on their own.

## Widget layouts

A widget layout is a whole desktop of widgets: which ones, their size, design and place. Glassbar comes with six, each filling its block without gaps: **Essentials**, **Productivity**, **Music**, **Information**, **Full dashboard** and **Minimal**. Pick one in Settings, from the bar’s menu or by searching its name, check the preview and apply it; widgets that stay glide to their new place, new ones fade in, and one click undoes it. Save your current desktop as a layout of your own and it joins the list.

## Built to stay out of the way

Widgets are not windows on top of your work. They live on the desktop layer, below every app, and stop drawing whenever the desktop is hidden.

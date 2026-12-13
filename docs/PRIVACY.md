# Privacy

Glassbar has no account, no analytics and no telemetry. Your settings, notes, clipboard history, screen time and everything else it keeps stay in `%APPDATA%\glassbar` (or the `glassbar-data` folder in portable mode) and never leave your PC.

It only goes online for the features below. Each request goes straight from your PC to the service listed; Glassbar has no server of its own in between.

| Feature | Service | What is sent | When |
| --- | --- | --- | --- |
| Weather | `api.open-meteo.com`, `geocoding-api.open-meteo.com` | Your city name (to find it) and its rounded coordinates | Every so often while the weather shows in the bar or a widget |
| Updates | `api.github.com`, `github.com` | Nothing about you: it asks for the latest Glassbar release | At most once a day, installed copy only; can be turned off in *Settings → About* |
| News widget | Google News or the RSS feeds you add (and their images) | The feed address | While the widget is visible |
| Stocks widget | `query1.finance.yahoo.com` | The symbols you follow | While the widget is visible, or every 5 min if you set price alerts |
| Currency conversion in search | `www.ecb.europa.eu` | Nothing about you (daily reference rates) | When you convert currencies |
| Translate / define in search | `api.mymemory.translated.net`, `wikipedia.org` | The text you asked to translate or look up | Only when you ask |
| Synced lyrics | `lrclib.net` | The song title and artist that is playing | Only with lyrics turned on |
| GitHub widget and CI in the bar | `api.github.com` | The public repositories you listed | Every 15 min while in use |
| Network widget | `www.cloudflare.com`, `speed.cloudflare.com` | Nothing about you (public IP and a 10 MB speed test) | Only when you click it |
| Local AI models | `127.0.0.1:11434` (Ollama, on your own PC) | Nothing leaves your PC | When you search `ollama` |

Opening a web result, a link or a search engine from Glassbar simply opens it in your browser.

While a fullscreen app (a game, a video) is in front, background refreshes pause.

Crash and freeze notes are written to `crash.log` and `bloqueos.log` in the settings folder and stay there. The diagnostics page (*Settings → About*) lets you copy them for an issue; your user name is replaced with `…` and nothing is sent unless you paste it yourself.

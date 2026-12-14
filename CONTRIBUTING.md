# Contributing to Glassbar

Thanks for wanting to help. Glassbar is a single native Rust program (Win32 + Direct2D, no web runtime), so getting started only needs Rust and Windows 11.

## Build and run

```powershell
cargo build --release
.\target\release\glassbar.exe
```

The code and its comments are in English, and so are the README, issues and pull requests. User-facing texts are written in Spanish, the source language of the translation table, and translated in `src/i18n_table.rs`. Either language is fine in a pull request discussion.

## Before you open a pull request

- Run the tests: `cargo test --release`. All of them must pass.
- Keep it small: one fix or one feature per pull request.
- Screenshots: use demo mode (`MACBAR_DEMO=1`) so no personal data (names, files, notifications) ends up in an image. [docs/TESTING.md](docs/TESTING.md) lists the variables that render panels and widgets to PNG without touching your desktop.
- New user-facing text goes through `i18n::t("…")` (Spanish original). Add the English to `src/i18n_table.rs` and refresh the language files with `cargo test -- --ignored language_templates`.
- Keep the look minimal: the accent colour only in small details, nothing that moves when idle, and no CPU use when nothing changes.
- Nothing new that goes online without a reason the user can see. If you add a connection, add a row to [docs/PRIVACY.md](docs/PRIVACY.md).

## Translating

Languages live in [`idiomas/`](idiomas), one plain text file each (`"Spanish original" = "translation";`, with the English as a comment above every line). To try yours without building, copy the file to `%APPDATA%\glassbar\idiomas\` and pick the language in *Settings → General*. A new language is a new file with the same layout: open an issue and we'll add it to the picker.

## Good first issues

Issues labelled [`good first issue`](https://github.com/PelayoNaredo/glassbar/labels/good%20first%20issue) are small and self-contained. Comment on one before starting so two people don't do the same work.

## Reporting a bug

Use the bug report template. *Settings → About → Diagnostics → Copy* puts the version, Windows build, displays and recent errors on the clipboard (your user name is replaced with `…`); paste it into the issue.

## Ideas and security

Open ideas, grouped by area, are in [ROADMAP.md](ROADMAP.md); open an issue before starting on a big one. Security problems go through a private report, not an issue: see [SECURITY.md](SECURITY.md).

Everyone taking part is expected to follow the [Code of Conduct](CODE_OF_CONDUCT.md).

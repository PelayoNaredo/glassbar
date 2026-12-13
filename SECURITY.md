# Security policy

## Supported versions

Only the [latest release](https://github.com/PelayoNaredo/glassbar/releases/latest) gets security fixes.
Glassbar can update itself from *Settings → About*.

## Reporting a vulnerability

Please **don't open a public issue** for a security problem. Report it privately through GitHub:
**[Report a vulnerability](https://github.com/PelayoNaredo/glassbar/security/advisories/new)**
(the *Security* tab of the repository).

Include what you found, how to reproduce it, the Glassbar version (*Settings → About → Diagnostics → Copy*)
and what an attacker could do with it. You should get a first reply within a week. Once a fix is released,
the advisory is published and you are credited unless you'd rather not be.

## What counts

Things we especially want to hear about:

- The updater accepting a file that isn't an official release, or being tricked into running something.
- `glassbar://` links (themes and other actions) doing more than they say, or doing it without asking.
- Plugin scripts, automations or the search box running commands nobody asked for.
- Anything that sends data off the machine that isn't listed in [docs/PRIVACY.md](docs/PRIVACY.md).
- Saved data (clipboard history, settings) readable by other users of the same PC.

Glassbar runs with your normal user rights and never asks for administrator rights; a problem that needs an
attacker who already controls your account is usually out of scope, but tell us if you're unsure.

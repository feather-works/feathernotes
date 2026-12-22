# FeatherNotes

[![Discord](https://img.shields.io/badge/Discord-Maragon.Dev-5865F2?logo=discord&logoColor=white)](https://discord.gg/b4Epb4eSSH)

Lightweight notepad from the FeatherWorks suite, written in Rust with [pelicano](https://github.com/feather-works/pelicano).

- Tabs that come back as you left them, unsaved changes included
- Find (Ctrl+F) and replace (Ctrl+H), match case or whole word, next and previous match (F3 / Shift+F3), go to line, Ctrl+wheel zoom
- Move lines with Alt+↑/↓ and duplicate them with Ctrl+Shift+D
- Logs that grow are followed live, like `tail -f`
- Byte view (hex) of any file
- Markdown with hidden markup, formatting bar and clickable tasks
- 30+ encodings, automatic detection and repair of broken accents
- Show invisible characters
- Selection word count, and transform the selection: upper/lower case, Base64, URL, HTML and `\n` escapes (all local)
- Sticky notes on the desktop: colors, pin to the background (X11 and Windows; Wayland does not allow it), list with trash
- System shortcut for a new sticky note (Super+Alt+N on GNOME, Win+Alt+N on Windows), tray icon and start with the system

## Feedback

Menu ☰ → **Enviar opinião…** opens a draft (email or GitHub issue) with your text, the app version and the system. You review it and press send; the app itself sends nothing. It asks once on its own, on the tenth launch.

## Install

Download the [latest release](https://github.com/feather-works/feathernotes/releases/latest) or install it with the FeatherWorks Launcher:

- Linux: `feathernotes-linux-amd64.deb`, or the `.tar.gz` and run `instalar.sh`
- Windows: `FeatherNotes-windows-x64.exe`

## Build

```bash
cargo run --release
cargo test
pacote/gerar.sh   # installers, in pacote/saida/
```

License: GPL-3.0.

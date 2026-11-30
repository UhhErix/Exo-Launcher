# Exo — agent instructions

The desktop suite lives in `apps/launcher/`. Its working rules are in [`apps/launcher/AGENTS.md`](apps/launcher/AGENTS.md): read that file before changing anything, and run commands from `apps/launcher/` unless it says otherwise. The shipped UI is native (`apps/launcher/native-ui/`, Rust on Rune); the .NET host spawns `exo-ui.exe`. WebView2 remains for browser-hosted pages.

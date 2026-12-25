# Geminardo

Ultra-lightweight **100% Rust** Windows widget that monitors your real-time **Gemini** quota (`Weekly` & `5-hour` limits) directly from `agy.exe usage --json` — with **0 tokens** consumed.

## Features

- **Borderless rounded window** with custom retro titlebar (draggable)
- **Two skins:**
  - **Cottagecore** (pastel gingham, sage green, warm parchment, pixel toadstool & daisies)
  - **Windows XP** (classic Luna blue, `#ECE9D8` beige, glossy green segmented bars)
- **Bilingual:** Español / English (toggle from the mushroom menu)
- **Auto-updates every 5 seconds** (0 tokens)
- **System tray icon:** pixel mushroom with hover tooltip showing your 5-hour remaining percentage
- **Start with Windows** toggle in the mushroom menu
- **Ultra-low RAM:** `< 1 MB` working set thanks to zero external crates + `K32EmptyWorkingSet`
- **Tiny binary:** ~126 KB standalone `.exe` with embedded icon resource

## Requirements

- Windows 10/11
- [Antigravity CLI (`agy`)](https://antigravity.google) installed and signed in (`agy login`)

## Build

```powershell
cargo build --release
```

Output: `target\release\Geminardo.exe`

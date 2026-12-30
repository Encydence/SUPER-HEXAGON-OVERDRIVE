<picture>
  <source media="(prefers-color-scheme: dark)" srcset="./assets/banner-dark.svg" />
  <source media="(prefers-color-scheme: light)" srcset="./assets/banner-light.svg" />
  <img alt="SUPER-HEXAGON-OVERDRIVE — Super Hexagon Steam PC" src="./assets/banner-dark.svg" width="100%" />
</picture>

<br />

> **Native 16:9 / 21:9 / 32:9 Ultrawide (`Hor+`), true 4K / HiDPI sharpness, 240–1000 FPS with exact 60 Hz physics & symmetrical turning, NVIDIA Reflex Low Latency, Native Windows `HDR10 PQ`, and an authentic In-Game Settings Menu for *Super Hexagon* (Steam PC).**

![Platform](https://img.shields.io/badge/Platform-Windows%2010%2F11%20(x86%20%2B%20x64)-0078D6?style=flat-square&logo=windows)
![Display](https://img.shields.io/badge/Display-16%3A9%20%7C%2021%3A9%20%7C%2032%3A9%20Hor%2B%20%7C%204K%20HiDPI-00A8E8?style=flat-square)
![NVIDIA](https://img.shields.io/badge/NVIDIA-Reflex%20(Off%20%7C%20On%20%7C%20On%2BBoost)-76B900?style=flat-square&logo=nvidia)
![HDR](https://img.shields.io/badge/HDR-HDR10%20PQ%20Rec.2020%20(ST.2084)-FF8C00?style=flat-square)
![FPS](https://img.shields.io/badge/FPS-60%E2%80%931000%20FPS%20%7C%20Exact%2060Hz%20Physics-8957E5?style=flat-square)
![UI](https://img.shields.io/badge/Menu-Native%20In--Game%20Settings%20(F1)-6E7681?style=flat-square)
![Steam](https://img.shields.io/badge/Steam-Windows%20%26%20Proton%20Compatible-1B2838?style=flat-square&logo=steam)

---

## Features

- **True Hor+ Widescreen & Ultrawide (`16:9`, `21:9`, `32:9` & arbitrary aspect ratios)**
  - **Zero zoom, zero stretching, zero black bars** — reveals the full playfield on both sides while keeping exact 1:1 vanilla vertical FOV and object size.
  - Dynamically expands the engine's wall draw culling distance (`3500` → up to `6800+`) on **21:9** and **32:9** monitors so incoming walls never pop in mid-screen.
  - Three live modes (`F3`):
    - **Native Wide (Edge HUD)** — anchors HUD elements to screen edges.
    - **Ultrawide (Center HUD)** — full ultrawide playfield with HUD centered in the classic 16:10 zone (ideal for 32:9 super-ultrawides).
    - **Vanilla 16:10 (Bars)** — original presentation with black pillarbox bars.

- **True 4K & HiDPI Sharpness (`Per-Monitor DPI Awareness V2`)**
  - Fixes Windows DPI scaling virtualization (e.g. 150% scaling on a 4K display forcing the game down to 1440p) so FreeType fonts and vector geometry render natively at full physical resolution (`3840×2160` and beyond).

- **High Frame Rate Unlock (`60` – `1000 FPS`, default `240 FPS`)**
  - Preserves **100% vanilla 60 Hz game speed & timer accuracy** (removes 0.1 delta-time quantization and preserves fractional accumulator remainder).
  - Fixes the engine's sub-degree truncation bug at >60 FPS so **left and right turning speeds are 100% symmetrical and exact (`540°/s` / `420°/s`)**.
  - *Tip: Disable VSync in Super Hexagon's built-in Options menu if FPS is capped to your monitor refresh rate.*

- **NVIDIA Reflex Low Latency (`OFF` / `ON` / `ON + BOOST`)**
  - Real dynamic **NVAPI** integration (`NvAPI_D3D_SetSleepMode`, `NvAPI_D3D_Sleep`, and official pipeline latency markers) + `IDXGIDevice1::SetMaximumFrameLatency(1)`.
  - Automatically falls back to **DXGI Low Latency (`MaxFrameLatency = 1`)** on AMD and Intel GPUs with zero extra dependencies.

- **Native HDR10 PQ (`R10G10B10A2` + `BT.2020` + `ST.2084`)**
  - Forces D3D11 backend, detects Windows HDR & display peak luminance via `IDXGIOutput6`, sets HDR10 mastering metadata (`IDXGISwapChain4::SetHDRMetaData`), and runs a custom Wide Color Gamut BT.2020 PQ shader.
  - Cleanly falls back to standard SDR on non-HDR displays.

- **Native In-Game Settings UI & Keyboard-Only Polish**
  - Renders directly with Super Hexagon's own `data/fonts/bumpitup.ttf` font and 30° slanted trapezoid design.
  - Adds a matching **`F1 - SETTINGS`** corner badge in the top-left of the Main Menu (mirroring `ESC - QUIT`), and cleanly hides background HUD/text while Settings is open so only the classic rotating 3D background spins behind it.
  - Always hides the mouse cursor and confines it inside the game window while focused (automatically released on `Alt+Tab`).

<p align="center">
  <img src="./assets/settings-screenshot.jpg" alt="SUPER-HEXAGON-OVERDRIVE — Native In-Game Settings Menu (4K HDR10 PQ)" width="100%" />
</p>

---

## Installation (1 Step)

1. Download **`SUPER-HEXAGON-OVERDRIVE-v1.0.0.zip`** from [**Releases**](../../releases).
2. Extract **`version.dll`** into your Super Hexagon installation folder (next to `SuperHexagon.exe`):
   - Default Steam path: `C:\Program Files (x86)\Steam\steamapps\common\Super Hexagon\`
3. Launch the game! `SuperHexagonOverdrive.ini` is created automatically on first run.

> **Linux / Steam Deck (Proton):** Add the following to Steam Launch Options:
> ```
> WINEDLLOVERRIDES="version=n,b" %command%
> ```

> **Uninstall:** Simply delete `version.dll` (and optionally `SuperHexagonOverdrive.ini` / `.log`). No original game files are modified on disk.

---

## Controls & Hotkeys

- **`F1`** or **`Insert`** — Open / Close native **Settings** screen
  - **`↑` / `↓`** (or **`W` / `S`**) — Select option
  - **`←` / `→`** (or **`A` / `D`**) — Adjust value (`Shift` = fast step, `Ctrl` = ±1 px)
  - **`Space`** or **`Enter`** — Apply & Save all settings to `SuperHexagonOverdrive.ini`
  - **`Esc`** — Close Settings
- **`F2`** — Quick toggle **HDR10 PQ** ON / OFF (live A/B comparison)
- **`F3`** — Cycle **Widescreen / Ultrawide** mode
- **`Alt + Enter`** — Toggle **Borderless Fullscreen** / **Windowed**

---

## Building from Source

Requires Rust with the 32-bit GNU toolchain (`SuperHexagon.exe` is 32-bit x86):

```powershell
rustup toolchain install 1.85.0-i686-pc-windows-gnu --force-non-host
powershell -ExecutionPolicy Bypass -File .\build.ps1
```

To build and auto-install into your Steam folder:

```powershell
powershell -ExecutionPolicy Bypass -File .\build.ps1 -Install
```

Output binary: `target\release\version.dll`.

---

## Compatibility

- **Supported Game Version:** Super Hexagon Steam PC (2022 FNA3D Windows build).
- **OS:** Windows 10 / 11 (64-bit & 32-bit) and Linux / Steam Deck via Proton.
- **GPUs:** NVIDIA (full NVAPI Reflex + HDR10 PQ), AMD & Intel (DXGI Low Latency + HDR10 PQ).

---

## License

MIT License — see [LICENSE](LICENSE).

<p align="center">
  <img src="https://github.com/user-attachments/assets/4ae70845-a934-4430-9e5b-c35545c04156" alt="Shin Megami Tensei IV" width="117" height="108">
</p>

# Shin Megami Tensei IV for PC (smt4-recomp Fork)

A native PC build (Linux & Windows) of *Shin Megami Tensei IV* (3DS, USA) powered by static recompilation.

This repository is a **fork of [`Invictus-potens/smt4-recomp`](https://github.com/Invictus-potens/smt4-recomp)**, built on top of [`fearkov/3dsrecomp`](https://github.com/fearkov/3dsrecomp) and a locally vendored, enhanced [`fearkov/zakuro`](https://github.com/fearkov/zakuro) runtime (`vendor/zakuro`).

> **No game files or recompiled game code are included, and there is no prebuilt download.**
> You build the game locally from your own decrypted dump of *Shin Megami Tensei IV* (USA).
> What the build generates (`code/` and the final `smt4` binary) contains recompiled game code — **do not share or redistribute it.**
> This project is not affiliated with Atlus, SEGA, or Nintendo.

---

## Contents

- [What This Fork Adds](#what-this-fork-adds)
- [Upstream Features](#upstream-features)
- [Requirements](#requirements)
- [Installation & Building (Linux)](#installation--building-linux)
- [Installation & Building (Windows)](#installation--building-windows)
- [Running & Recommended Setup](#running--recommended-setup)
- [Controls & Hotkeys](#controls--hotkeys)
- [Cheats & Enhancements](#cheats--enhancements)
- [Mods & Texture Packs](#mods--texture-packs)
- [Extracting Assets](#extracting-assets)
- [Troubleshooting](#troubleshooting)
- [Credits](#credits)
- [License](#license)

---

## What This Fork Adds

On top of everything in [`Invictus-potens/smt4-recomp`](https://github.com/Invictus-potens/smt4-recomp), this fork introduces:

1. **Authoritative RAM-Driven Auto Screen Layouts (2 Modes, Toggle Live with `F6` / `F9`)**
   Reads SMT IV's official `AsdSequence` singleton (`0x004E3F54`) and `MessageManager` (`0x0043E188`), plus zero-cost PICA200 bottom-screen draw tracking, to transition layouts smoothly in real time:
   - **`Auto (RAM): Dynamic Split`** *(Non-Overlay)* — Keeps the top screen **100% fullscreen** during boot, ATLUS logo, intro FMV, cutscenes, and plain dialogue; smoothly shrinks the top screen left and brings in a crisp, solid, non-overlapping bottom screen on the right whenever needed, always keeping the main screen larger (Explore 65%/31%, Dialog Choices 61%/35%, Title 58%/38%, Battle & Menus/Mikado 56%/40%).
   - **`Auto (RAM): Overlay`** — Top screen always stays **100% fullscreen** (never shrinks or splits), with smart translucent Picture-in-Picture placement per scene (Explore right-center, Battle bottom-left, Dialog Choices upper-right, Menus floating right) and shader-level Pure-Black Auto-Hide.
   - **Conversation Auto-Focus** — Plain dialog boxes automatically hide the second screen so you focus on dialogue; dialog choices automatically pop up/split cleanly without covering text.
   - **`F10` Quick Hide** — Temporarily hides/restores the second screen in either mode.

2. **True 60 FPS & 120 FPS at Exact 1.0x Game Speed (`F4`)**
   - **`30 FPS (Native)`** — Original console frame pacing.
   - **`60 FPS (3D Interp)`** — True 60 FPS via Zakuro's 3D vertex-shader twin interpolation at **100% normal speed** (no 2x-speed glitch).
   - **`120 FPS (3D Interp + 120Hz)`** — Dual-clock scheduler decoupling 59.83 Hz console emulation from 119.65 Hz Vulkan `MAILBOX` presentation + GPU sub-frame blending (`t=0.25 / 0.50 / 0.75 / 1.00`), immune to Wayland 60 Hz `RedrawRequested` throttling and audio underruns.
   - **Automatic Conflict Guard** — Automatically disables the built-in 2x-speed `"60 FPS"` cheat enhancement while `60 FPS` or `120 FPS` mode is active, and displays live presented FPS + emulation speed (`%`) in the HUD and title bar.

3. **Native Linux PIE Build Support**
   - Fixes x86_64 PIE relocation errors on Linux (`-fPIC` in `tools/build/src/patch.rs`), tested natively on Linux (Wayland + Vulkan RADV).

---

## Upstream Features

All features from [`Invictus-potens/smt4-recomp`](https://github.com/Invictus-potens/smt4-recomp) are preserved:

- **Static Recompilation**: ARM11 game code translated ahead of time to C and compiled natively (95%+ native; fallback handled by Zakuro).
- **True Widescreen (16:9 & 21:9)**: Renders a wider 3D camera frustum rather than stretching.
- **In-Game Multipliers**: x2 / x3 / x5 for Macca, Hero EXP, Demon EXP, and App Points.
- **Easy Recruit**: Guaranteed favorable demon negotiation outcomes.
- **Hidden Alignment Tracker**: Corner Law/Chaos readout and live alignment-shift notices.
- **Community Cheats, Texture Packs, LayeredFS Mods, Save States, Controller Support**.

---

## Requirements

- **OS**: Linux (64-bit, Wayland or X11) or Windows 10/11 (64-bit).
- **GPU**: Vulkan-capable GPU (strongly recommended for 60/120 FPS 3D interpolation and direct GPU presentation; OpenGL 3.3 fallback supported).
- **Game Dump**: Your own **decrypted** dump of *Shin Megami Tensei IV* (USA), Title ID `00040000000E5C00`, as `.3ds` or `.cci`.
  - *Japanese voices (Undub)*: Patch your decrypted dump with an undub patch first and build against the patched `.3ds`.
- **Disk & RAM**: ~10 GB free disk space and at least 8 GB RAM for compiling the recompiled C library.
- **Tools**: Git, a 64-bit C compiler (`gcc` / `clang`), and [Rust](https://rustup.rs) (`cargo`).

---

## Installation & Building (Linux)

### 1. Install system dependencies

**Fedora / Nobara:**
```bash
sudo dnf install git gcc gcc-c++ make cmake pkg-config \
  wayland-devel libxkbcommon-devel libX11-devel libXi-devel \
  alsa-lib-devel vulkan-loader-devel glslang
```

**Ubuntu / Debian / Pop!_OS:**
```bash
sudo apt update
sudo apt install git build-essential cmake pkg-config \
  libwayland-dev libxkbcommon-dev libx11-dev libxi-dev \
  libasound2-dev libvulkan-dev glslang-tools
```

**Arch / CachyOS / SteamOS:**
```bash
sudo pacman -S git base-devel cmake pkgconf \
  wayland libxkbcommon libx11 libxi alsa-lib vulkan-icd-loader glslang
```

### 2. Install Rust
```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"
```

### 3. Clone this repository
```bash
git clone https://github.com/naswasbanned/smt4dynamic.git smt4-recomp
cd smt4-recomp
```

### 4. Build the game from your decrypted ROM
Place or point to your decrypted USA `.3ds` / `.cci` dump and run:
```bash
cargo build-game "/path/to/Shin Megami Tensei IV (USA).3ds"
```

What `cargo build-game` does automatically:
1. Checks your toolchain and validates the ROM is a decrypted USA dump (`00040000000E5C00`).
2. Fetches & builds the pinned version of `3dsrecomp`.
3. Recompiles the game's ARM11 code into `code/`, applies this project's C overrides/patches (with `-fPIC` on Linux), and archives `code/librecomp.a`.
4. Compiles the native release binary at `target/release/smt4` using the vendored `vendor/zakuro` runtime.
5. Installs the game's cheat file into `~/.local/share/zakuro/cheats/00040000000E5C00.txt`.

> The first full build takes **15–25 minutes** depending on CPU cores (add `--low-priority` if you want to keep using your PC comfortably during compilation). Subsequent Rust/layout/runtime rebuilds only require `cargo build --release` (~10–30 seconds).

---

## Installation & Building (Windows)

### Option A: Windows Launcher App (Recommended — Easiest)

The easiest way on Windows is the standalone GUI launcher (**no command line needed**):

1. Download **`smt4dynamic-launcher.exe`** from [**Releases**](https://github.com/naswasbanned/smt4dynamic/releases).
2. Double-click `smt4dynamic-launcher.exe`.
3. **Step 1 — Your game**: Click **Choose the file…** (or **Choose the folder…**) and select your decrypted *Shin Megami Tensei IV* (USA) `.3ds` / `.cci` dump.
4. **Step 2 — Tools**: If Git, Rust (GNU), or 64-bit GCC is missing, click the **Install** button next to it (`winget` installs it automatically), then click **Check again**.
5. **Step 3 — Project source**: Click **Download** (automatically pulls `naswasbanned/smt4dynamic` and checks for future updates).
6. **Step 4 — Build and play**: Click **Build the game** (progress bar tracks all 7 steps; takes ~15–25 min on first build), then click **Play**!

> `smt4dynamic-launcher.exe` holds **no game files or game code** — everything is recompiled locally from your own dump.

### Option B: Manual Command Line

#### 1. Install prerequisites
- [Git](https://git-scm.com)
- MinGW-w64 64-bit GCC:
  ```powershell
  winget install BrechtSanders.WinLibs.POSIX.UCRT
  ```
- [Rust](https://rustup.rs) configured with the **GNU** toolchain:
  ```powershell
  rustup default stable-x86_64-pc-windows-gnu
  ```

#### 2. Clone & build
```powershell
git clone https://github.com/naswasbanned/smt4dynamic.git smt4-recomp
cd smt4-recomp
cargo build-game "C:\path\to\Shin Megami Tensei IV (USA).3ds"
```

When finished, the executable is at `target\release\smt4.exe`.
*(To compile the Windows launcher yourself: `cd launcher && cargo build --release` → `launcher\target\release\smt4-launcher.exe`.)*

---

## Running & Recommended Setup

Keep your decrypted ROM file at the path you pass on the command line (the binary reads game assets/RomFS from it while running native recompiled code).

**Linux:**
```bash
./target/release/smt4 "/path/to/Shin Megami Tensei IV (USA).3ds"
```

**Windows:**
```powershell
.\target\release\smt4.exe "C:\path\to\Shin Megami Tensei IV (USA).3ds"
```

**Optional debug flags:**
- `SMT4_AUDIT=1` — Shows live RAM sequence ID, message/choice flags, bottom-screen draw count, and active layout state in the corner + stderr.
- `RUST_LOG="zakuro::fps=debug,zakuro=info,cranelift_jit=warn"` — Logs exact emulated vs presented FPS every 500 ms.

### Recommended In-Game Settings (`Esc` → Settings / Cheats)
1. **Settings → Graphics → Presented with**: `Vulkan` + **Draw the 3D on the GPU** enabled.
2. **Settings → Graphics → Target FPS**: `60 FPS (3D Interp)` (or `120 FPS (3D Interp + 120Hz)` on 120Hz+ monitors / for lower latency) — cycle anytime with **`F4`**.
3. **Settings → Graphics → Screens**: Pick **`Auto (RAM): Dynamic Split`** or **`Auto (RAM): Overlay`** — toggle anytime with **`F6` / `F9`**.
4. **Widescreen**: Set **Top screen shape** to `16:9` (or `21:9`) AND enable the matching **Widescreen 16:9 / 21:9** cheat in `Esc → Cheats` (takes effect on the next scene transition).
5. **Do NOT enable the legacy `"60 FPS"` Enhancement** in `Cheats` — that code speeds up game logic to 2x. Use **`Target FPS` (`F4`)** instead for smooth 60/120 FPS at true 1.0x speed.

Saves, save states, cheats, and settings live in:
- **Linux**: `~/.local/share/zakuro` and `~/.config/zakuro/settings.toml`
- **Windows**: `%APPDATA%\zakuro`

---

## Controls & Hotkeys

All buttons are remappable in `Esc → Settings`; gamepads work out of the box.

| 3DS Input | Default Key | | Emulator / Fork Feature | Key |
|---|---|---|---|---|
| A / B | `X` / `Z` | | Open Menu | `Escape` |
| X / Y | `S` / `A` | | Pause | `F1` |
| L / R | `Q` / `W` | | **Cycle Target FPS (30 / 60 / 120)** | **`F4`** |
| ZL / ZR | `1` / `2` | | Save / Load State | `F5` / `F8` |
| Start / Select | `Enter` / `Backspace` | | **Toggle Auto Overlay ↔ Dynamic Split** | **`F6` / `F9`** |
| D-Pad | Arrow keys | | **Temporarily Hide / Restore 2nd Screen** | **`F10`** |
| Circle Pad | `I` `J` `K` `L` | | Fullscreen | `F11` |
| C-Stick | `T` `F` `G` `H` | | Fast Forward | Hold `Tab` |
| Touch Screen | Left Mouse Click | | Tilt Console | Right Mouse Drag |

---

## Cheats & Enhancements

Open `Esc → Cheats` in-game:

| Cheat | Description |
|---|---|
| Widescreen 16:9 / 21:9 *(smt4-recomp)* | Wider 3D camera frustum. Match with *Top screen shape* in Settings. |
| Macca / Hero EXP / Demon EXP / App Points x2, x3, x5 *(smt4-recomp)* | Enable only one multiplier per category. |
| Show Alignment / Alignment Notices *(smt4-recomp)* | Displays hidden Law/Chaos score (+9 Law, -9 Chaos) and choice shift notifications. |
| Easy Recruit *(smt4-recomp)* | Guarantees favorable demon negotiations. |
| Community Cheats | Max Macca, 9999 App Points, All Items, Hero Max EXP, HP/MP, Stats. |

Technical docs: [MULTIPLIERS.md](docs/MULTIPLIERS.md), [WIDESCREEN.md](docs/WIDESCREEN.md), [RECRUIT.md](docs/RECRUIT.md), [ALIGNMENT.md](docs/ALIGNMENT.md).

---

## Mods & Texture Packs

Place mods in the game's mods folder (`~/.local/share/zakuro/mods/00040000000E5C00/` on Linux, `%APPDATA%\zakuro\mods\00040000000E5C00\` on Windows):

- **`textures/`**: Citra/Azahar-compatible PNG texture packs (`tex1_..._mip0.png`).
- **`romfs/`**: Luma3DS LayeredFS file replacements.

Code mods (`code.bin`, `code.ips`, `exefs`) are not supported because the game's code is statically recompiled. See [MODDING.md](docs/MODDING.md) and [UPSCALE.md](docs/UPSCALE.md).

---

## Extracting Assets

`tools/extract` extracts textures (PNG), models (CGFX), text (UTF-8), audio (WAV), and cutscenes (MP4) from your own dump:

```bash
cd tools/extract
cargo build --release
./target/release/smt4-extract "/path/to/Shin Megami Tensei IV (USA).3ds" ./smt4-assets
```

See [ASSETS.md](docs/ASSETS.md). Do not share extracted assets.

---

## Troubleshooting

- **"... but it is encrypted: it isn't a decrypted dump"**: Dump and decrypt your own USA cartridge with GodMode9 first.
- **"is title ..., this project is for Shin Megami Tensei IV (USA)"**: Only the USA release (`00040000000E5C00`) is supported.
- **Game runs at 2x speed**: The legacy `"60 FPS"` cheat enhancement was previously enabled (or baked into an old save state). Ensure `Target FPS` (`F4`) is set to `60 FPS` or `120 FPS` (which disables the conflicting cheat) and load an in-game save or reset once.
- **120 FPS counter on a 60 Hz display**: `120 FPS` mode renders and presents at ~120 FPS via Vulkan `MAILBOX` (reducing input latency on 60 Hz screens and outputting full 120 Hz on 120Hz/144Hz+ displays). During heavy CPU-decoded Mobiclip FMVs, extra sub-frames drop gracefully while keeping game speed at 100% and audio glitch-free.
- **Squeezed/stretched image**: Make sure *Top screen shape* in Settings matches the *Widescreen* cheat (both `16:9`, both `21:9`, or both off).
- **Windows GCC / linker issues**: Install WinLibs (`winget install BrechtSanders.WinLibs.POSIX.UCRT`) and use `rustup default stable-x86_64-pc-windows-gnu` (not MSVC or Strawberry Perl's older GCC).

---

## Credits

- **[Invictus-potens](https://github.com/Invictus-potens/smt4-recomp)** — Original author of `smt4-recomp` (static recompilation workflow, widescreen/multiplier/recruit/alignment patches, asset extractor, and documentation) that this fork is based on.
- **[fearkov](https://github.com/fearkov)** — Author of [3dsrecomp](https://github.com/fearkov/3dsrecomp) and [Zakuro](https://github.com/fearkov/zakuro), which power the static recompiler and 3DS runtime.
- **lucky** — Original 60 FPS / 30 FPS AR codes from [Reshiban/60FPS-AR-CHEATS-3DS](https://github.com/Reshiban/60FPS-AR-CHEATS-3DS).
- **JourneyOver** & original code authors — Community cheats from [JourneyOver/CTRPF-AR-CHEAT-CODES](https://github.com/JourneyOver/CTRPF-AR-CHEAT-CODES).
- **Atlus** — Creators of *Shin Megami Tensei IV*.

---

## License

[MIT](LICENSE) — applies solely to the original code and patches in this repository. It does not cover *Shin Megami Tensei IV* or any assets/recompiled output derived from it.

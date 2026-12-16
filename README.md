# Darkroom

A native, GPU-accelerated desktop photo library and non-destructive RAW/JPEG editor inspired by Lightroom. Darkroom reads photos directly from local folders on your machine — nothing is uploaded or copied to a server.

Darkroom is built 100% in Rust using **[GPUI](https://www.gpui.rs/)** (`gpui-ce` + `wgpu`) for native GPU-rendered UI and Vulkan/Metal/DirectX 12 photo processing, with zero webview, Node.js, or IPC overhead.

## Features

- **Native folder import** — link local photo folders in place; originals remain untouched on disk
- **Persistent SQLite v3 catalogs** — multiple catalogs, roots, relinking, backups, package export/import, and recovery journals
- **RAW & standard formats** — native LibRaw NEF decoding (plus optional macOS Nikon SDK helper) alongside native JPEG, PNG, WebP, AVIF, and TIFF decoding
- **Virtualized Library** — smooth `uniform_list` Dynamic (justified aspect-ratio) and Square Contact Sheet grids, instant NFKD diacritic-stripped search, smart albums, collections, keywords, stacks, curation (flags, 0–5 star ratings, 5 color labels), and exact SHA-256 duplicate review
- **Full Develop v3 GPU pipeline** — White Balance (presets, sliders, eyedropper), Auto Tone, Basic Tone, Presence (Texture/Clarity/Dehaze), interactive RGB/Channel Tone Curves, Point Color, 8-band HSL Color Mixer, 3-way Color Grading, Detail (Sharpening, Noise Reduction, Denoise), Optics & Crop/Perspective geometry, non-destructive Local Masks (Linear/Radial/Brush/Luminance/Color Range + offline ONNX Subject & Sky AI masking), Cleanup (Heal/Clone/Red-Eye), Vignette & Grain, Presets, Persistent History, Snapshots, Virtual Copies, and XMP sidecars
- **Actual-size 1:1 viewing & Split Compare** — on-demand 384px full-resolution GPU detail tiles in Develop and linked/independent Select vs. Candidate Compare
- **Native multi-format export** — JPEG, PNG, WebP, AVIF, and TIFF with embedded sRGB ICC profiles, EXIF/IPTC/XMP metadata & GPS controls, resizing, collision policies, progress, cancellation, and Show in Folder

## Getting Started

Install stable Rust (1.95+) and a C/C++ toolchain with `libclang`.

On Ubuntu 24.04 / Debian:

```bash
sudo apt install build-essential libclang-dev libxkbcommon-dev libxkbcommon-x11-dev \
  libwayland-dev libxcb1-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev \
  libfontconfig1-dev libvulkan-dev
cargo run --release
```

On macOS, install Xcode Command Line Tools (`xcode-select --install`), then run `cargo run --release`.
On Windows, install Visual Studio C++ Build Tools and LLVM (set `LIBCLANG_PATH` if outside default locations), then run `cargo run --release`.

To launch immediately with the 7 bundled demo photos in an isolated data directory:

```bash
DARKROOM_USER_DATA=/tmp/darkroom-demo DARKROOM_AUTO_DEMO=1 cargo run --release
```

### Existing Libraries

Darkroom preserves full compatibility with the existing `darkroom` user data directory (`~/.config/darkroom` on Linux, `~/Library/Application Support/darkroom` on macOS, `%APPDATA%\darkroom` on Windows), SQLite v3 catalogs, XMP sidecars, presets, defaults, camera profiles, and Develop history. Set `DARKROOM_USER_DATA` to isolate development or benchmark profiles.

## Testing & Benchmarks

```bash
# Run all unit tests and end-to-end catalog / GPU / CPU / export integration tests
cargo test --workspace

# Run the release engine benchmark (1,000-photo import, queries, GPU Fit/Detail/Export)
cargo run --release -p darkroom-engine --example bench_gpui
```

### Measured Performance (Linux Ryzen 9 5900X + RTX 3080 Vulkan)

| Workload | Rust/Tauri Baseline | **GPUI Native** | Speedup / Reduction |
| --- | ---: | ---: | ---: |
| Cold launch to first frame | 1,273 ms | **188.5 ms** | **6.75× faster** |
| Idle PSS memory | 288.5 MiB | **93.5 MiB** | **3.09× lower (-67.6%)** |
| 1,000-photo live import to visible | 536.0 ms | **416.9 ms** | **22.2% faster** |
| 1,000-photo Library PSS (10s) | 714.1 MiB | **180.2 MiB** | **3.96× lower (-74.8%)** |
| Full 1,000-photo snapshot query | 36.0 ms | **15.86 ms** | **2.27× faster** |
| Develop v3 Fit edit 1224×816 GPU | 60–69 ms | **0.83 ms** | **72×–83× faster** |
| Zoomed 1:1 384px detail tile GPU | 82–85 ms | **0.40 ms** | **205× faster** |
| 1-megapixel GPU export render | 27.0–32.6 ms | **0.79 ms** | **34×–41× faster** |

See [docs/gpui-migration.md](docs/gpui-migration.md) for the full architecture and benchmark breakdown.

## Architecture

```text
Cargo.toml                    Rust workspace root
crates/darkroom-engine/       Core catalog, Develop v3 GPU/CPU renderer, LibRaw/codecs, ONNX AI, export
crates/darkroom-app/          Native GPUI desktop application (Library, Develop, Compare, Catalog Manager, Export)
vendor/                       Vendored LibRaw & IPTC libraries
native/                       Optional macOS Nikon SDK helper & file transaction helper sources
public/demo/                  Bundled demo photographs
docs/                         Architecture, migration, and performance measurements
```

## Keyboard Shortcuts

- **Navigation**: Arrow keys (`←`/`→`/`↑`/`↓`), `Shift+←`/`→` extend selection, `Enter` open Develop, `Esc` back/close overlay
- **Curation**: `P` Pick, `X` Reject, `U` Clear flag, `0`–`5` Star rating, `6`–`9` & `]` Color labels
- **Library**: `/` or `Cmd/Ctrl+F` Search, `Q` Quick Collection, `B` / `Shift+B` Album, `Delete`/`Backspace` Archive/Remove
- **Develop**: `Cmd/Ctrl+Z` / `Cmd/Ctrl+Shift+Z` Undo/Redo, `\` Before/After, `+`/`-` Zoom, `K` Brush mask, `M` Linear gradient, `Shift+M` Radial gradient, `O` Toggle mask overlay
- **Global**: `Cmd/Ctrl+Shift+I` Import folder, `Cmd/Ctrl+O` Catalog Manager, `Cmd/Ctrl+Shift+E` Export, `Cmd/Ctrl+,` Preferences, `Cmd/Ctrl+Q` Quit

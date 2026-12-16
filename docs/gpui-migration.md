# GPUI Native Migration & Performance Report

Darkroom has been fully migrated from Tauri 2 + React + Vite + OS WebView to a **100% pure-Rust, GPU-accelerated GPUI desktop application**.

## Architecture Overview

```text
Cargo.toml                          Workspace root (darkroom-engine + darkroom-app)
vendor/                             Vendored LibRaw & IPTC C/Rust crates
crates/darkroom-engine/src/
  lib.rs                            Tauri-free Backend, Tokio broadcast events, RawSources, GPU runner
  gpu.rs                            Direct wgpu Vulkan/Metal/DX12 engine with zero-JSON submission & BGRA8 readback
  compute.rs                        Rayon-parallel native image kernels (depth, denoise, raw details, super-res)
  catalog/                          SQLite v3 catalogs, scans, import, migration, backups, history
  develop/                          Presets, defaults, batches, camera profiles, develop assets, jobs
  native/                           LibRaw NEF decoder, Nikon helper, standard codecs, XMP/EXIF/IPTC, export encoder
  v3/                               Complete Develop v3 pipeline (documents, geometry, splines, masking, GLSL->Vulkan shaders, hybrid GPU/CPU renderer, analysis/Auto Tone, XMP)
  library_query.rs                  In-memory search (NFKD diacritic-stripped), smart albums, curation/format filters, stacks, folder tree, exact duplicates
  image_pipeline.rs                 BGRA8 thumbnail LRU, embedded NEF preview fast-path, quantized Develop source cache, 384px 1:1 detail tile cache
  ai_inference.rs                   Pure-Rust offline ONNX inference (`tract-onnx`) for Subject (512×512) & Sky (384×384) masking
  export_runner.rs                  In-process full-res decode -> tiled GPU/CPU v3 render -> JPEG/PNG/WebP/AVIF/TIFF encode with ICC/EXIF/XMP
crates/darkroom-app/src/
  main.rs                           GPUI application bootstrap, Tokio I/O runtime, OS menus & global keybindings
  ui/                               Warm dark palette theme, BGRA8->RenderImage bridge, interactive sliders, native TextInput, modal widgets
  state/                            DarkroomApp GPUI Entity, zero-IPC async bridges, O(1) entry/doc-tag indices, GPU atlas eviction
  views/
    shell.rs                        Module spine, Preferences modal, Background Job drawer, action handlers
    library/                        Virtualized `uniform_list` Dynamic & Square grids, SidePanel, Toolbar, CurationBar, Duplicates, Modals
    develop/                        GPU-painted RGB Histogram & Tone Curve, interactive pan/zoom/1:1/crop/mask/cleanup Canvas, EditPanel, History/Defaults/Info/Batch drawers, Filmstrip
    compare.rs                      Split Select/Candidate Compare view with linked/independent zoom & pan
    catalog_manager.rs              Catalog switcher, roots, relink, admin diagnostics/backup/export/validate/optimize, GPU & format support report
    export_dialog.rs                Export modal with format/quality/size/metadata/GPS/conflict controls, live progress/cancel, and 4-column summary
```

## Key Architectural Performance Wins

1. **Zero IPC / Zero WebView Overhead**: Every catalog query, Develop render, thumbnail decode, ONNX AI mask, and export runs directly inside one Rust process. No WebKitGTK/WebView2 process, no JavaScript heap/GC, no JSON/binary IPC round-trips, and no WebWorker `postMessage` copies.
2. **Direct BGRA8 GPU Readback**: `darkroom-engine::gpu` converts rendered pixels directly to GPUI's native BGRA8 layout inside its Rayon-parallel row packer, wrapping straight into `gpui::RenderImage` with zero intermediate decode or channel swizzle pass.
3. **Zero-Leak GPUI Texture Atlas Eviction**: Replaced Develop preview frames, invalidated 1:1 detail tiles, and evicted thumbnails (>400 cache ceiling) are queued and explicitly released via `window.drop_image(...)` on the next frame.
4. **O(1) Library Frame Lookups & Virtualized Lists**: `DarkroomApp` maintains an `O(1)` `entry_index` and precomputed `doc_tags` cache so GPUI's `uniform_list` renders only visible rows at 60–120 fps even on large catalogs, with semaphore-bounded concurrent thumbnail decoding.
5. **Backward Compatibility Preserved**: Retains the existing `~/.config/darkroom` (`DARKROOM_USER_DATA`) SQLite v3 catalog format, XMP sidecars, presets, defaults, camera profiles, Develop history, and Nikon SDK helper support.

## Measured Performance Comparison (Release Mode)

Measured on Linux x86_64 (AMD Ryzen 9 5900X + NVIDIA GeForce RTX 3080 Vulkan, 1600×1000 Xvfb display for live desktop runs) using the same 1,000-copy bundled JPEG fixture and 1224×816 Develop workload documented in [docs/performance/README.md](performance/README.md) and [docs/native-renderer.md](native-renderer.md):

| Benchmark | Electron Baseline | Rust/Tauri Baseline | **GPUI Native (Measured)** | Improvement vs Tauri |
| --- | ---: | ---: | ---: | ---: |
| **Cold launch to first rendered frame** | 828.0 ms | 1,273.0 ms | **188.5 ms** | **6.75× faster (-85.2%)** |
| **Idle PSS memory (1s after ready)** | 338.4 MiB | 288.5 MiB | **93.5 MiB** | **3.09× lower (-67.6%)** |
| **1,000-photo live import to visible** | 688.5 ms | 536.0 ms | **416.9 ms** | **1.29× faster (-22.2%)** |
| **1,000-photo loaded Library PSS (10s)** | 646.7 MiB | 714.1 MiB | **180.2 MiB** (0.0 MiB drift 2s→10s) | **3.96× lower (-74.8%)** |
| **Full 1,000-photo catalog snapshot query** | 36.60 ms | 36.00 ms | **15.86 ms** (p95: 16.08 ms) | **2.27× faster (-55.9%)** |
| **Library in-memory filter + sort (1,000 items)** | — | — | **0.323 ms** | Sub-millisecond |
| **Develop v3 Fit edit 1224×816 GPU (+ histogram)** | — | 60–69 ms (p95: 68–87 ms) | **0.83 ms** (p95: 1.44 ms) | **72×–83× faster** |
| **Zoomed 1:1 384px detail tile (GPU)** | — | 82–85 ms | **0.40 ms** (p95: 2.91 ms) | **205× faster** |
| **1-megapixel GPU export render** | 110.1 ms (WebGL) | 27.0–32.6 ms | **0.79 ms** | **34×–41× faster** |
| **Full end-to-end JPEG export (decode+GPU+ICC+write)** | — | — | **39.79 ms** | Single-process native |
| **360px thumbnail decode (serial)** | — | — | **9.12 ms / thumb** | Parallelized up to 6 workers |

## Reproducing Tests & Benchmarks

```bash
# Run all unit tests + end-to-end catalog/GPU/CPU/export integration test
cargo test --workspace

# Run release engine benchmark (1,000-photo import, queries, GPU Fit/Detail/Export)
cargo run --release -p darkroom-engine --example bench_gpui

# Build and run the native GPUI desktop application
cargo run --release -p darkroom
```

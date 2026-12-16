use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, atomic::AtomicBool};
use std::time::Instant;

use darkroom_engine::Backend;
use darkroom_engine::export_runner::{ExportOptions, run_export_batch};
use darkroom_engine::image_pipeline::ImagePipeline;
use darkroom_engine::library_query::{
    CatalogView, EntryMetadata, LibraryViewSettings, LibraryWorkspaceState,
    parse_catalog_query_snapshot, resolve_library_result,
};
use darkroom_engine::v3::document::DevelopDocumentV3;
use darkroom_engine::v3::renderer::{
    OutputPixelFormat, RenderQuality, RenderRegion, RenderRequest,
};
use serde_json::json;

fn median(mut xs: Vec<f64>) -> f64 {
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    xs[xs.len() / 2]
}

fn p95(mut xs: Vec<f64>) -> f64 {
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let idx = ((xs.len() as f64) * 0.95).ceil() as usize;
    xs[idx.saturating_sub(1).min(xs.len() - 1)]
}

#[tokio::main]
async fn main() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let demo_dir = repo_root.join("public").join("demo");
    let demo_files: Vec<PathBuf> = std::fs::read_dir(&demo_dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("jpg"))
        .collect();
    assert!(!demo_files.is_empty());

    let tmp = std::env::temp_dir().join(format!("darkroom-bench-{}", uuid::Uuid::new_v4()));
    let user_data = tmp.join("user-data");
    let photos_1000 = tmp.join("photos-1000");
    let export_dir = tmp.join("exports");
    std::fs::create_dir_all(&user_data).unwrap();
    std::fs::create_dir_all(&photos_1000).unwrap();
    std::fs::create_dir_all(&export_dir).unwrap();
    unsafe {
        std::env::set_var("DARKROOM_USER_DATA", &user_data);
    }

    // Create 1,000 copies of the 7 bundled JPEGs (matching docs/performance/README.md!)
    for i in 0..1000 {
        let src = &demo_files[i % demo_files.len()];
        let dst = photos_1000.join(format!("photo_{i:04}.jpg"));
        std::fs::hard_link(src, &dst)
            .or_else(|_| std::fs::copy(src, &dst).map(|_| ()))
            .unwrap();
    }

    let backend = Backend::new().expect("Backend::new");
    let pipeline = Arc::new(ImagePipeline::new());

    println!("=== Darkroom GPUI Engine Benchmark (Release) ===");
    if let Ok(info) = darkroom_engine::gpu_info_sync() {
        println!(
            "GPU Adapter: {}",
            serde_json::to_string(&info).unwrap_or_default()
        );
    }

    // 1. 1,000-photo catalog import (create + scan + query, matching docs/performance/README.md!)
    let t0 = Instant::now();
    let created = backend
        .invoke(
            "darkroom:catalog-create",
            json!([{ "displayName": "Bench 1000" }, photos_1000.to_string_lossy()]),
        )
        .await
        .expect("catalog-create");
    let session = &created["session"];
    let cid = session["catalogId"].as_str().unwrap().to_owned();
    let sid = session["sessionId"].as_str().unwrap().to_owned();
    let root_id = session["roots"][0]["rootId"].as_str().unwrap().to_owned();
    let scan = backend
        .invoke(
            "darkroom:catalog-start-scan",
            json!([{ "catalogId": cid, "sessionId": sid, "rootId": root_id }]),
        )
        .await
        .expect("start-scan");
    let op_id = scan["operationId"].as_str().unwrap();
    let _ = backend
        .invoke(
            "darkroom:catalog-wait-operation",
            json!([{ "catalogId": cid, "sessionId": sid, "operationId": op_id }]),
        )
        .await
        .expect("wait-operation");
    let snapshot = backend
        .invoke(
            "darkroom:catalog-query",
            json!([{ "catalogId": cid, "sessionId": sid }]),
        )
        .await
        .expect("catalog-query");
    let parsed = parse_catalog_query_snapshot(&snapshot);
    let entries = parsed.entries.unwrap();
    let import_ms = t0.elapsed().as_secs_f64() * 1000.0;
    println!(
        "1. 1,000-photo catalog import:       {:7.2} ms  (entries: {}, Tauri baseline: 536.0 ms)",
        import_ms,
        entries.len()
    );

    // 2. 20 full catalog snapshot queries (in-process zero-IPC!)
    let mut query_times = Vec::new();
    for _ in 0..20 {
        let t = Instant::now();
        let _snap = backend
            .invoke(
                "darkroom:catalog-query",
                json!([{ "catalogId": cid, "sessionId": sid }]),
            )
            .await
            .unwrap();
        query_times.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    println!(
        "2. Full 1,000-photo snapshot query:  {:7.2} ms median / {:6.2} ms p95  (Tauri baseline: 36.0 ms)",
        median(query_times.clone()),
        p95(query_times)
    );

    // 3. Library in-memory filter + sort over 1,000 photos
    let meta: HashMap<String, EntryMetadata> = HashMap::new();
    let ws = LibraryWorkspaceState::default();
    let mut filter_times = Vec::new();
    for _ in 0..20 {
        let t = Instant::now();
        let r = resolve_library_result(
            &entries,
            &meta,
            &Default::default(),
            &ws,
            &CatalogView::All,
            &LibraryViewSettings {
                sort: "date".into(),
                text_query: "photo_05".into(),
                ..Default::default()
            },
        );
        std::hint::black_box(r.photo_count);
        filter_times.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    println!(
        "3. Library query/sort (1,000 items): {:7.3} ms median",
        median(filter_times)
    );

    // 4. Develop v3 GPU Fit edit (1224x816 BGRA8, matching docs/native-renderer.md!)
    let first = &entries[0];
    let src = pipeline
        .load_develop_source_sync(
            &backend,
            &cid,
            &sid,
            &first.asset_id,
            first.is_raw(),
            Some(2560),
        )
        .expect("load_develop_source_sync");

    let mut doc = DevelopDocumentV3::default();
    doc.tone.basic.contrast = 16.0;
    doc.tone.basic.highlights = -20.0;
    doc.tone.basic.shadows = 18.0;
    doc.presence.clarity = 12.0;
    doc.color.global.vibrance = 15.0;

    // 3 warmups
    for i in 0..3 {
        doc.tone.basic.exposure = 0.1 * i as f64;
        let _ = pipeline
            .renderer
            .render(
                "bench-fit",
                &src,
                &doc,
                &RenderRequest {
                    output_width: 1224,
                    output_height: 816,
                    region: None,
                    quality: RenderQuality::Preview,
                    pixel_format: OutputPixelFormat::Bgra8,
                    compute_histogram: true,
                    sampled_histogram: true,
                    want_tone_input: false,
                    want_scene_headroom: false,
                },
                &HashMap::new(),
            )
            .unwrap();
    }

    let mut fit_times = Vec::new();
    let mut used_gpu = false;
    for i in 0..15 {
        doc.tone.basic.exposure = -0.5 + 0.08 * i as f64;
        let t = Instant::now();
        let r = pipeline
            .renderer
            .render(
                "bench-fit",
                &src,
                &doc,
                &RenderRequest {
                    output_width: 1224,
                    output_height: 816,
                    region: None,
                    quality: RenderQuality::Preview,
                    pixel_format: OutputPixelFormat::Bgra8,
                    compute_histogram: true,
                    sampled_histogram: true,
                    want_tone_input: false,
                    want_scene_headroom: false,
                },
                &HashMap::new(),
            )
            .unwrap();
        used_gpu = r.used_gpu;
        std::hint::black_box(&r.pixels);
        fit_times.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    println!(
        "4. Fit edit 1224x816 ({}):           {:7.2} ms median / {:6.2} ms p95  (Tauri baseline: 60-69 / 68-87 ms)",
        if used_gpu { "GPU" } else { "CPU" },
        median(fit_times.clone()),
        p95(fit_times)
    );

    // 5. Zoomed 1:1 Detail Tile (384x384 GPU)
    let mut tile_times = Vec::new();
    for i in 0..15 {
        doc.tone.basic.exposure = -0.4 + 0.07 * i as f64;
        let t = Instant::now();
        let tile = pipeline
            .render_detail_tile(
                "bench-tile",
                &src,
                &doc,
                src.width,
                src.height,
                RenderRegion {
                    x: (src.width / 3).min(src.width.saturating_sub(384)),
                    y: (src.height / 3).min(src.height.saturating_sub(384)),
                    width: 384.min(src.width),
                    height: 384.min(src.height),
                },
                &HashMap::new(),
            )
            .unwrap();
        std::hint::black_box(&tile.bgra);
        tile_times.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    println!(
        "5. Zoomed 1:1 384px detail tile:     {:7.2} ms median / {:6.2} ms p95  (Tauri baseline: 82-85 ms)",
        median(tile_times.clone()),
        p95(tile_times)
    );

    // 6. 1-megapixel GPU export (1224x816 RGBA8 float-tiled render)
    let mut export_render_times = Vec::new();
    for _ in 0..5 {
        let t = Instant::now();
        let r = pipeline
            .renderer
            .render(
                "bench-export",
                &src,
                &doc,
                &RenderRequest {
                    output_width: 1224,
                    output_height: 816,
                    region: None,
                    quality: RenderQuality::Export,
                    pixel_format: OutputPixelFormat::Rgba8,
                    compute_histogram: false,
                    sampled_histogram: false,
                    want_tone_input: false,
                    want_scene_headroom: false,
                },
                &HashMap::new(),
            )
            .unwrap();
        std::hint::black_box(&r.pixels);
        export_render_times.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    println!(
        "6. 1-megapixel GPU export render:    {:7.2} ms median  (Tauri baseline: 27.0-32.6 ms)",
        median(export_render_times)
    );

    // 7. Full end-to-end JPEG export (decode + render + ICC/EXIF/XMP + write)
    let mut opts = ExportOptions::default();
    opts.output_dir = Some(export_dir.to_string_lossy().into_owned());
    opts.format = "jpeg".into();
    opts.size_mode = "long-edge".into();
    opts.max_edge = 1224;
    opts.conflict_policy = "replace".into();
    let t_exp = Instant::now();
    let sum = run_export_batch(
        backend.clone(),
        pipeline.clone(),
        cid.clone(),
        sid.clone(),
        vec![first.clone()],
        meta,
        opts,
        Arc::new(AtomicBool::new(false)),
        Arc::new(|_| {}),
    )
    .await
    .unwrap();
    assert_eq!(sum.exported, 1);
    println!(
        "7. Full end-to-end JPEG export:      {:7.2} ms",
        t_exp.elapsed().as_secs_f64() * 1000.0
    );

    // 8. Thumbnail decode batch (20 thumbnails)
    let t_th = Instant::now();
    for e in entries.iter().take(20) {
        let _ = pipeline
            .load_thumbnail(&backend, &cid, &sid, &e.id, &e.asset_id, e.is_raw(), 360, None)
            .unwrap();
    }
    println!(
        "8. 20 thumbnails decode (360px):     {:7.2} ms ({:.2} ms/thumb)",
        t_th.elapsed().as_secs_f64() * 1000.0,
        t_th.elapsed().as_secs_f64() * 1000.0 / 20.0
    );

    backend.shutdown();
    let _ = std::fs::remove_dir_all(&tmp);
}

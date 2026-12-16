use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, atomic::AtomicBool};

use darkroom_engine::Backend;
use darkroom_engine::export_runner::{ExportOptions, run_export_batch};
use darkroom_engine::image_pipeline::ImagePipeline;
use darkroom_engine::library_query::{
    CatalogView, EntryMetadata, LibraryViewSettings, LibraryWorkspaceState,
    build_exact_duplicate_groups, build_folder_tree, parse_catalog_query_snapshot,
    resolve_library_result,
};
use darkroom_engine::v3::document::{
    CleanupComponent, CleanupEllipse, CurvePoint, DevelopDocumentV3, GradingWheel,
    LocalAdjustmentValues, LocalBasicSettings, LocalMaskV3, MaskExpression, MaskSource, Point2,
    PointColorAdjustment, RepairSource,
};
use darkroom_engine::v3::renderer::{
    OutputPixelFormat, RenderQuality, RenderRegion, RenderRequest,
};
use darkroom_engine::v3::xmp::{parse_develop_xmp, serialize_develop_xmp};
use darkroom_engine::v3::{
    analyze_tone_input_and_propose_auto_tone, propose_neutral_white_balance,
};
use serde_json::json;

fn demo_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("public")
        .join("demo")
}

#[tokio::test]
async fn full_catalog_develop_gpu_cpu_and_export_workflow() {
    let tmp = std::env::temp_dir().join(format!("darkroom-e2e-{}", uuid::Uuid::new_v4()));
    let user_data = tmp.join("user-data");
    let export_dir = tmp.join("exports");
    std::fs::create_dir_all(&user_data).unwrap();
    std::fs::create_dir_all(&export_dir).unwrap();
    unsafe {
        std::env::set_var("DARKROOM_USER_DATA", &user_data);
    }

    let backend = Backend::new().expect("Backend::new");
    let pipeline = Arc::new(ImagePipeline::new());

    // 1. Create catalog from bundled demo folder
    let demo_path = demo_dir();
    assert!(demo_path.exists(), "demo folder missing: {:?}", demo_path);
    let created = backend
        .invoke(
            "darkroom:catalog-create",
            json!([{ "displayName": "E2E Demo" }, demo_path.to_string_lossy()]),
        )
        .await
        .expect("catalog-create");
    let session = &created["session"];
    let cid = session["catalogId"].as_str().expect("catalogId").to_owned();
    let sid = session["sessionId"].as_str().expect("sessionId").to_owned();
    let root_id = session["roots"][0]["rootId"]
        .as_str()
        .expect("rootId")
        .to_owned();

    // Scan root & wait for completion
    let scan = backend
        .invoke(
            "darkroom:catalog-start-scan",
            json!([{ "catalogId": cid, "sessionId": sid, "rootId": root_id }]),
        )
        .await
        .expect("start-scan");
    let op_id = scan["operationId"].as_str().expect("operationId");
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
    let entries = parsed.entries.expect("parsed entries");
    assert_eq!(entries.len(), 7, "expected all 7 bundled demo photos");

    // 2. Verify library query, folder tree, and duplicate detection
    let meta: HashMap<String, EntryMetadata> = HashMap::new();
    let ws = LibraryWorkspaceState::default();
    let res = resolve_library_result(
        &entries,
        &meta,
        &Default::default(),
        &ws,
        &CatalogView::All,
        &LibraryViewSettings::default(),
    );
    assert_eq!(res.photo_count, 7);
    let (total_in_tree, _tree) = build_folder_tree(&entries);
    assert_eq!(total_in_tree, 7);
    let dups = build_exact_duplicate_groups(&entries, &Default::default());
    assert!(dups.is_empty(), "7 unique demo photos should have 0 duplicates");

    // 3. Thumbnail pipeline
    let first = &entries[0];
    let thumb_unedited = pipeline
        .load_thumbnail(
            &backend,
            &cid,
            &sid,
            &first.id,
            &first.asset_id,
            first.is_raw(),
            360,
            None,
        )
        .expect("unedited thumbnail");
    assert!(thumb_unedited.width > 0 && thumb_unedited.height > 0);
    assert_eq!(
        thumb_unedited.bgra.len(),
        (thumb_unedited.width * thumb_unedited.height * 4) as usize
    );

    // 4. Full Develop v3 GPU pipeline: tone, curve, mixer, grading, point color, mask, vignette/grain
    let src = pipeline
        .load_develop_source_sync(
            &backend,
            &cid,
            &sid,
            &first.asset_id,
            first.is_raw(),
            Some(2048),
        )
        .expect("load_develop_source_sync");

    let mut doc = DevelopDocumentV3::default();
    doc.tone.basic.exposure = 0.45;
    doc.tone.basic.contrast = 18.0;
    doc.tone.basic.highlights = -25.0;
    doc.tone.basic.shadows = 22.0;
    doc.presence.clarity = 15.0;
    doc.presence.dehaze = 8.0;
    doc.color.global.vibrance = 14.0;
    doc.color.mixer.blue.saturation = 20.0;
    doc.color.grading.shadows = GradingWheel {
        hue_degrees: 215.0,
        saturation: 16.0,
        luminance: -5.0,
    };
    doc.color.point_color.adjustments.push(PointColorAdjustment {
        id: "pc-1".into(),
        enabled: true,
        source_hue_degrees: 35.0,
        source_saturation: 0.5,
        source_luminance: 0.5,
        hue_shift_degrees: 8.0,
        saturation_shift: 0.12,
        luminance_shift: 0.05,
        hue_range_degrees: 30.0,
        saturation_range: 0.5,
        luminance_range: 0.5,
        falloff: 0.5,
    });
    doc.tone.curves.rgb = vec![
        CurvePoint { x: 0.0, y: 0.02 },
        CurvePoint { x: 0.25, y: 0.22 },
        CurvePoint { x: 0.75, y: 0.80 },
        CurvePoint { x: 1.0, y: 0.98 },
    ];
    doc.local.masks.push(LocalMaskV3 {
        id: "m-grad".into(),
        name: "Top Gradient".into(),
        enabled: true,
        expression: MaskExpression::Source {
            id: "m-grad:s".into(),
            enabled: true,
            source: MaskSource::LinearGradient {
                start: Point2 { x: 0.5, y: 0.0 },
                end: Point2 { x: 0.5, y: 0.45 },
            },
        },
        adjustments: LocalAdjustmentValues {
            basic: LocalBasicSettings {
                exposure: -0.35,
                ..Default::default()
            },
            ..Default::default()
        },
    });
    doc.effects.post_crop.vignette = -22.0;
    doc.effects.post_crop.grain = 18.0;

    let rendered_gpu = pipeline
        .renderer
        .render(
            "e2e-gpu",
            &src,
            &doc,
            &RenderRequest {
                output_width: 1224,
                output_height: 816,
                region: None,
                quality: RenderQuality::Preview,
                pixel_format: OutputPixelFormat::Bgra8,
                compute_histogram: true,
                sampled_histogram: false,
                want_tone_input: true,
                want_scene_headroom: true,
            },
            &HashMap::new(),
        )
        .expect("GPU v3 render");
    assert_eq!(rendered_gpu.width, 1224);
    assert_eq!(rendered_gpu.height, 816);
    assert!(rendered_gpu.analysis.is_some());
    assert!(rendered_gpu.headroom.is_some());

    // Verify Auto Tone + Auto WB
    let tone_in = rendered_gpu.tone_input_rgba32f.as_ref().expect("tone input");
    match analyze_tone_input_and_propose_auto_tone(tone_in) {
        darkroom_engine::v3::AutoToneProposal::Proposal(v) => assert!(v.exposure.is_finite()),
        darkroom_engine::v3::AutoToneProposal::NoResult(reason) => {
            panic!("Auto Tone returned NoResult: {reason}")
        }
    }
    let wb = propose_neutral_white_balance(&[[0.45, 0.50, 0.40]]).expect("wb proposal");
    assert!(wb.temperature_kelvin.is_finite() && wb.tint.is_finite());

    // 5. Verify 1:1 Detail Tile
    let tile = pipeline
        .render_detail_tile(
            "e2e-tile",
            &src,
            &doc,
            1224,
            816,
            RenderRegion {
                x: 200,
                y: 150,
                width: 384,
                height: 384,
            },
            &HashMap::new(),
        )
        .expect("detail tile render");
    assert_eq!(tile.width, 384);
    assert_eq!(tile.height, 384);

    // 6. Verify CPU fallback path (Cleanup repair + Defringe)
    let mut cpu_doc = doc.clone();
    cpu_doc.optics.defringe.amount = 25.0;
    cpu_doc.cleanup.components.push(CleanupComponent::Repair {
        id: "h-1".into(),
        enabled: true,
        mode: "heal".into(),
        target: CleanupEllipse {
            center: Point2 { x: 0.5, y: 0.5 },
            radius_x: 0.04,
            radius_y: 0.04,
            rotation_degrees: 0.0,
        },
        source: RepairSource::Sampled {
            region: CleanupEllipse {
                center: Point2 { x: 0.4, y: 0.4 },
                radius_x: 0.04,
                radius_y: 0.04,
                rotation_degrees: 0.0,
            },
        },
        feather: 0.5,
        opacity: 1.0,
    });
    let rendered_cpu = pipeline
        .renderer
        .render(
            "e2e-cpu",
            &src,
            &cpu_doc,
            &RenderRequest {
                output_width: 480,
                output_height: 320,
                region: None,
                quality: RenderQuality::Preview,
                pixel_format: OutputPixelFormat::Bgra8,
                compute_histogram: true,
                sampled_histogram: false,
                want_tone_input: false,
                want_scene_headroom: false,
            },
            &HashMap::new(),
        )
        .expect("CPU fallback render");
    assert!(!rendered_cpu.used_gpu, "cleanup/defringe must select CPU fallback");
    assert_eq!(rendered_cpu.pixels.len(), 480 * 320 * 4);

    // 7. Verify XMP sidecar round-trip
    let xmp = serialize_develop_xmp(&doc, Some(4), Some("blue"), None, None, None, &["sunset".into()]);
    let parsed_doc = parse_develop_xmp(&xmp).expect("parse_develop_xmp");
    assert!((parsed_doc.tone.basic.exposure - 0.45).abs() < 1e-6);
    assert_eq!(parsed_doc.local.masks.len(), 1);

    // 8. Verify Export Runner across JPEG, PNG, WebP with ICC/EXIF/XMP
    let mut export_meta = HashMap::new();
    export_meta.insert(
        first.id.clone(),
        EntryMetadata {
            develop: Some(doc.to_json()),
            rating: 5,
            pick: "pick".into(),
            ..Default::default()
        },
    );
    for fmt in ["jpeg", "png", "webp"] {
        let mut opts = ExportOptions::default();
        opts.output_dir = Some(export_dir.to_string_lossy().into_owned());
        opts.format = fmt.into();
        opts.size_mode = "long-edge".into();
        opts.max_edge = 1024;
        opts.conflict_policy = "replace".into();
        let summary = run_export_batch(
            backend.clone(),
            pipeline.clone(),
            cid.clone(),
            sid.clone(),
            vec![first.clone()],
            export_meta.clone(),
            opts,
            Arc::new(AtomicBool::new(false)),
            Arc::new(|_| {}),
        )
        .await
        .expect("export batch");
        assert_eq!(
            summary.exported, 1,
            "format {fmt} should export 1 file, items: {:?}",
            summary.items
        );
        assert_eq!(summary.failed, 0, "format {fmt} should have 0 failures");
        let out_path = PathBuf::from(summary.items[0].output_path.as_ref().unwrap());
        assert!(out_path.exists(), "exported file missing: {:?}", out_path);
        assert!(std::fs::metadata(&out_path).unwrap().len() > 1000);
    }

    backend.shutdown();
    let _ = std::fs::remove_dir_all(&tmp);
}

use std::collections::HashMap;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::Backend;
use crate::image_pipeline::ImagePipeline;
use crate::library_query::{CatalogEntry, EntryMetadata};
use crate::v3::{
    CanonicalGeometry, DevelopDocumentV3, OutputPixelFormat, RenderQuality,
    cropped_output_dimensions,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportOptions {
    pub format: String,            // "jpeg" | "png" | "webp" | "avif" | "tiff"
    pub size_mode: String,         // "original" | "long-edge" | "fit"
    pub max_edge: u32,
    pub max_width: u32,
    pub max_height: u32,
    pub never_upscale: bool,
    pub quality: u8,
    pub lossless: bool,
    pub metadata_mode: String,     // "all" | "copyright" | "none"
    pub include_location: bool,
    pub filename_suffix: String,
    pub conflict_policy: String,   // "rename" | "skip" | "replace"
    #[serde(default)]
    pub output_dir: Option<String>,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            format: "jpeg".into(),
            size_mode: "original".into(),
            max_edge: 2048,
            max_width: 2048,
            max_height: 2048,
            never_upscale: true,
            quality: 90,
            lossless: false,
            metadata_mode: "all".into(),
            include_location: false,
            filename_suffix: String::new(),
            conflict_policy: "rename".into(),
            output_dir: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ExportProgress {
    pub index: usize,
    pub total: usize,
    pub entry_name: String,
    pub phase: String,
}

#[derive(Clone, Debug)]
pub struct ExportItemOutcome {
    pub entry_id: String,
    pub entry_name: String,
    pub status: String, // "exported" | "skipped" | "failed" | "cancelled"
    pub output_path: Option<String>,
    pub message: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ExportBatchSummary {
    pub exported: usize,
    pub skipped: usize,
    pub failed: usize,
    pub cancelled: usize,
    pub reveal_token: Option<String>,
    pub items: Vec<ExportItemOutcome>,
}

fn target_export_dimensions(src_w: u32, src_h: u32, opts: &ExportOptions) -> (u32, u32) {
    let (w, h) = (src_w.max(1), src_h.max(1));
    match opts.size_mode.as_str() {
        "long-edge" => {
            let max_e = opts.max_edge.clamp(1, 100_000);
            let long = w.max(h);
            if opts.never_upscale && long <= max_e {
                return (w, h);
            }
            let scale = max_e as f64 / long as f64;
            (
                ((w as f64 * scale).round() as u32).max(1),
                ((h as f64 * scale).round() as u32).max(1),
            )
        }
        "fit" => {
            let mw = opts.max_width.clamp(1, 100_000);
            let mh = opts.max_height.clamp(1, 100_000);
            let sx = mw as f64 / w as f64;
            let sy = mh as f64 / h as f64;
            let scale = sx.min(sy);
            let scale = if opts.never_upscale {
                scale.min(1.0)
            } else {
                scale
            };
            (
                ((w as f64 * scale).round() as u32).max(1),
                ((h as f64 * scale).round() as u32).max(1),
            )
        }
        _ => (w, h),
    }
}

#[allow(dead_code)]
fn export_extension(format: &str) -> &'static str {
    match format {
        "png" => "png",
        "webp" => "webp",
        "avif" => "avif",
        "tiff" => "tif",
        _ => "jpg",
    }
}

fn stem_for_entry(entry: &CatalogEntry, suffix: &str) -> String {
    let base = entry
        .name
        .rsplit_once('.')
        .map_or(entry.name.as_str(), |(s, _)| s);
    let mut name = format!("{base}{suffix}");
    if entry.is_virtual() {
        let label = entry
            .display_name
            .as_deref()
            .unwrap_or("copy")
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
            .collect::<String>();
        let short_id: String = entry.id.chars().take(8).collect();
        name.push_str(&format!("-{label}-{short_id}"));
    }
    name
}

#[allow(clippy::too_many_arguments)]
pub async fn run_export_batch(
    backend: Arc<Backend>,
    pipeline: Arc<ImagePipeline>,
    catalog_id: String,
    session_id: String,
    entries: Vec<CatalogEntry>,
    metadata: HashMap<String, EntryMetadata>,
    options: ExportOptions,
    cancel: Arc<AtomicBool>,
    on_progress: Arc<dyn Fn(ExportProgress) + Send + Sync>,
) -> Result<ExportBatchSummary, String> {
    if entries.is_empty() {
        return Err("No photos selected for export.".into());
    }
    let suggested = stem_for_entry(&entries[0], &options.filename_suffix);
    let mut unique_asset_ids: Vec<String> = Vec::new();
    for e in &entries {
        if !unique_asset_ids.contains(&e.asset_id) {
            unique_asset_ids.push(e.asset_id.clone());
        }
    }
    let mut choose_req = json!({
        "catalogId": catalog_id,
        "sessionId": session_id,
        "count": entries.len(),
        "suggestedFilename": suggested,
        "format": options.format,
        "assetIds": unique_asset_ids,
    });
    if let Some(dir) = &options.output_dir {
        choose_req["directory"] = json!(dir);
    }
    let dest = backend
        .invoke("darkroom:choose-export-destination", json!([choose_req]))
        .await?;
    if dest.is_null() || dest.get("cancelled").and_then(Value::as_bool) == Some(true) {
        return Ok(ExportBatchSummary {
            exported: 0,
            skipped: 0,
            failed: 0,
            cancelled: entries.len(),
            reveal_token: None,
            items: Vec::new(),
        });
    }
    let token = dest["token"]
        .as_str()
        .ok_or("Export destination token missing.")?
        .to_owned();

    let mut summary = ExportBatchSummary {
        exported: 0,
        skipped: 0,
        failed: 0,
        cancelled: 0,
        reveal_token: None,
        items: Vec::with_capacity(entries.len()),
    };
    let total = entries.len();

    for (idx, entry) in entries.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            summary.cancelled += 1;
            summary.items.push(ExportItemOutcome {
                entry_id: entry.id.clone(),
                entry_name: entry.name.clone(),
                status: "cancelled".into(),
                output_path: None,
                message: Some("Cancelled by user".into()),
            });
            continue;
        }

        on_progress(ExportProgress {
            index: idx,
            total,
            entry_name: entry.name.clone(),
            phase: "Decoding".into(),
        });

        let doc = metadata
            .get(&entry.id)
            .and_then(|m| m.develop.as_ref())
            .and_then(|v| DevelopDocumentV3::from_json(v).ok())
            .unwrap_or_default();

        let source_res = {
            let p = pipeline.clone();
            let b = backend.clone();
            let cid = catalog_id.clone();
            let sid = session_id.clone();
            let aid = entry.asset_id.clone();
            let is_raw = entry.is_raw();
            tokio::task::spawn_blocking(move || {
                p.load_develop_source_sync(&b, &cid, &sid, &aid, is_raw, None)
            })
            .await
            .map_err(|e| e.to_string())?
        };
        let source = match source_res {
            Ok(s) => s,
            Err(err) => {
                summary.failed += 1;
                summary.items.push(ExportItemOutcome {
                    entry_id: entry.id.clone(),
                    entry_name: entry.name.clone(),
                    status: "failed".into(),
                    output_path: None,
                    message: Some(err),
                });
                continue;
            }
        };

        on_progress(ExportProgress {
            index: idx,
            total,
            entry_name: entry.name.clone(),
            phase: "Rendering".into(),
        });

        let geom = CanonicalGeometry::from_doc(
            source.width,
            source.height,
            source.exif_orientation,
            doc.optics.manual_distortion,
            &doc.geometry,
        );
        let (cw, ch) = cropped_output_dimensions(&geom);
        let (out_w, out_h) = target_export_dimensions(cw, ch, &options);
        let render_res = {
            let p = pipeline.clone();
            let doc_c = doc.clone();
            let sess = format!("export-{}", entry.id);
            tokio::task::spawn_blocking(move || {
                let res = p.renderer.render(
                    &sess,
                    &source,
                    &doc_c,
                    &crate::v3::renderer::RenderRequest {
                        output_width: out_w,
                        output_height: out_h,
                        region: None,
                        quality: RenderQuality::Export,
                        pixel_format: OutputPixelFormat::Rgba8,
                        compute_histogram: false,
                        sampled_histogram: false,
                        want_tone_input: false,
                        want_scene_headroom: false,
                    },
                    &HashMap::new(),
                );
                p.renderer.release_session(&sess);
                res
            })
            .await
            .map_err(|e| e.to_string())?
        };

        let rendered = match render_res {
            Ok(r) => r,
            Err(err) => {
                summary.failed += 1;
                summary.items.push(ExportItemOutcome {
                    entry_id: entry.id.clone(),
                    entry_name: entry.name.clone(),
                    status: "failed".into(),
                    output_path: None,
                    message: Some(err),
                });
                continue;
            }
        };

        on_progress(ExportProgress {
            index: idx,
            total,
            entry_name: entry.name.clone(),
            phase: "Encoding and writing".into(),
        });

        let stem = stem_for_entry(entry, "");
        let mut encode_opts = json!({
            "format": options.format,
            "conflict": options.conflict_policy,
            "filenameSuffix": options.filename_suffix,
            "metadata": options.metadata_mode,
            "includeLocation": options.include_location,
        });
        if matches!(options.format.as_str(), "jpeg" | "webp" | "avif") {
            if !(options.format == "webp" && options.lossless) {
                encode_opts["quality"] = json!(options.quality);
            }
        }
        if options.format == "webp" {
            encode_opts["lossless"] = json!(options.lossless);
        }
        let encode_args = vec![
            json!(token),
            json!(stem),
            json!({
                "width": rendered.width,
                "height": rendered.height,
            }),
            encode_opts,
        ];
        let b = backend.clone();
        let pixels = rendered.pixels;
        let save_res =
            tokio::task::spawn_blocking(move || b.encode_export_sync(&encode_args, pixels))
                .await
                .map_err(|e| e.to_string())?;
        match save_res {
            Ok(val) => {
                let status = val["status"].as_str().unwrap_or("exported");
                if status == "skipped" {
                    summary.skipped += 1;
                } else {
                    summary.exported += 1;
                }
                summary.items.push(ExportItemOutcome {
                    entry_id: entry.id.clone(),
                    entry_name: entry.name.clone(),
                    status: status.to_owned(),
                    output_path: val["path"]
                        .as_str()
                        .or_else(|| val["outputPath"].as_str())
                        .map(str::to_owned),
                    message: None,
                });
            }
            Err(err) => {
                summary.failed += 1;
                summary.items.push(ExportItemOutcome {
                    entry_id: entry.id.clone(),
                    entry_name: entry.name.clone(),
                    status: "failed".into(),
                    output_path: None,
                    message: Some(err),
                });
            }
        }
    }

    if let Ok(fin) = backend
        .invoke("darkroom:finalize-export", json!([{ "token": token }]))
        .await
    {
        summary.reveal_token = fin["revealToken"].as_str().map(str::to_owned);
    }

    Ok(summary)
}

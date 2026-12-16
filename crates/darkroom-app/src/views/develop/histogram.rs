use darkroom_engine::v3::DisplayAnalysis;
use gpui::{Context, Div, PathBuilder, canvas, div, point, prelude::*, px};

use crate::state::app_state::DarkroomApp;
use crate::ui::theme::Theme;

fn paint_channel_histogram(
    bins: &[u32],
    max_val: f32,
    bounds: gpui::Bounds<gpui::Pixels>,
    color: gpui::Hsla,
    window: &mut gpui::Window,
) {
    if bins.is_empty() || max_val <= 0.0 {
        return;
    }
    let ox: f32 = bounds.origin.x.into();
    let oy: f32 = bounds.origin.y.into();
    let w: f32 = bounds.size.width.into();
    let h: f32 = bounds.size.height.into();
    if w <= 2.0 || h <= 2.0 {
        return;
    }

    // Downsample 256 bins into 128 smooth display bins
    let display_bins = 128usize;
    let mut builder = PathBuilder::fill();
    builder.move_to(point(px(ox), px(oy + h)));
    for i in 0..display_bins {
        let b0 = bins.get(i * 2).copied().unwrap_or(0) as f32;
        let b1 = bins.get(i * 2 + 1).copied().unwrap_or(0) as f32;
        let avg = (b0 + b1) * 0.5;
        let norm = (avg / max_val).clamp(0.0, 1.0);
        let x = ox + (i as f32 / (display_bins - 1) as f32) * w;
        let y = oy + h - norm * (h - 4.0);
        builder.line_to(point(px(x), px(y)));
    }
    builder.line_to(point(px(ox + w), px(oy + h)));
    builder.close();
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

pub fn render_histogram_panel(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Div {
    let hist_opt: Option<DisplayAnalysis> = app.develop.histogram.clone();
    let headroom = app.develop.headroom.clone();
    let clip_open = app.develop.clip_details_open;

    // Extract EXIF summary from workspace analysis if available
    let exif_summary = app
        .workspace
        .analysis_by_entry_id
        .get(&app.develop.entry_id)
        .map(|an| {
            let mut parts = Vec::new();
            if let Some(iso) = an.get("iso").and_then(|v| v.as_u64()) {
                parts.push(format!("ISO {iso}"));
            }
            if let Some(fl) = an.get("focalLength").and_then(|v| v.as_f64()) {
                parts.push(format!("{fl:.0} mm"));
            }
            if let Some(ap) = an.get("aperture").and_then(|v| v.as_f64()) {
                parts.push(format!("f/{ap:.1}"));
            }
            if let Some(sh) = an.get("shutterSpeed").and_then(|v| v.as_str()) {
                parts.push(sh.to_owned());
            }
            parts.join("  ·  ")
        })
        .unwrap_or_default();

    let hist_for_paint = hist_opt.clone();

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .w_full()
                .h(px(108.0))
                .rounded(px(6.0))
                .bg(Theme::bg())
                .border_1()
                .border_color(Theme::border_subtle())
                .overflow_hidden()
                .relative()
                .child(
                    canvas(
                        move |_bounds, _window, _cx| {},
                        move |bounds, _, window, _cx| {
                            let Some(hist) = &hist_for_paint else {
                                return;
                            };
                            // Ignore extreme edge bins (0, 255) for vertical auto-scaling so clipping doesn't squash midtones
                            let mut max_v = 1u32;
                            for i in 2..254 {
                                max_v = max_v
                                    .max(hist.histogram.red.get(i).copied().unwrap_or(0))
                                    .max(hist.histogram.green.get(i).copied().unwrap_or(0))
                                    .max(hist.histogram.blue.get(i).copied().unwrap_or(0));
                            }
                            let scale = max_v as f32;
                            paint_channel_histogram(
                                &hist.histogram.red,
                                scale,
                                bounds,
                                Theme::hist_red(),
                                window,
                            );
                            paint_channel_histogram(
                                &hist.histogram.green,
                                scale,
                                bounds,
                                Theme::hist_green(),
                                window,
                            );
                            paint_channel_histogram(
                                &hist.histogram.blue,
                                scale,
                                bounds,
                                Theme::hist_blue(),
                                window,
                            );
                        },
                    )
                    .size_full(),
                ),
        )
        .when(!exif_summary.is_empty(), |el| {
            el.child(
                div()
                    .text_size(px(11.0))
                    .text_color(Theme::text_dim())
                    .child(exif_summary),
            )
        })
        // Clipping & scene headroom disclosure
        .when_some(hist_opt, |el, hist| {
            let total = hist.pixel_count.max(1) as f64;
            let pct = |c: u32| (c as f64 / total) * 100.0;
            let any_clip = hist.clipping.red.has_shadow_clipping
                || hist.clipping.red.has_highlight_clipping
                || hist.clipping.green.has_shadow_clipping
                || hist.clipping.green.has_highlight_clipping
                || hist.clipping.blue.has_shadow_clipping
                || hist.clipping.blue.has_highlight_clipping;
            el.child(
                div()
                    .id("hist-clip-toggle")
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px(11.0))
                    .text_color(Theme::text_faint())
                    .cursor_pointer()
                    .hover(|s| s.text_color(Theme::text_muted()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.develop.clip_details_open = !this.develop.clip_details_open;
                        cx.notify();
                    }))
                    .child(if any_clip {
                        "Clipping details ●"
                    } else {
                        "Clipping details"
                    })
                    .child(if clip_open { "▾" } else { "▸" }),
            )
            .when(clip_open, |el| {
                el.child(
                    div()
                        .p(px(8.0))
                        .rounded(px(6.0))
                        .bg(Theme::panel_raised())
                        .flex()
                        .flex_col()
                        .gap(px(3.0))
                        .text_size(px(10.5))
                        .text_color(Theme::text_muted())
                        .child(format!(
                            "R: {:.2}% sh / {:.2}% hi",
                            pct(hist.clipping.red.shadows),
                            pct(hist.clipping.red.highlights)
                        ))
                        .child(format!(
                            "G: {:.2}% sh / {:.2}% hi",
                            pct(hist.clipping.green.shadows),
                            pct(hist.clipping.green.highlights)
                        ))
                        .child(format!(
                            "B: {:.2}% sh / {:.2}% hi",
                            pct(hist.clipping.blue.shadows),
                            pct(hist.clipping.blue.highlights)
                        ))
                        .when_some(headroom, |el, hr| {
                            el.child(format!(
                                "Scene headroom: p99 +{:.2} EV · max +{:.2} EV",
                                hr.percentile99_stops_above_sdr, hr.maximum_stops_above_sdr
                            ))
                        }),
                )
            })
        })
}

use darkroom_engine::v3::DisplayAnalysis;
use gpui::{Context, Div, PathBuilder, canvas, div, point, prelude::*, px};

use crate::state::app_state::DarkroomApp;
use crate::ui::theme::Theme;

fn paint_channel_histogram(
    bins: &[u32],
    max_val: f32,
    bounds: gpui::Bounds<gpui::Pixels>,
    fill_color: impl Into<gpui::Background>,
    stroke_color: impl Into<gpui::Background>,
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

    let display_bins = 128usize;
    let mut fill_pb = PathBuilder::fill();
    let mut stroke_pb = PathBuilder::stroke(px(1.0));
    fill_pb.move_to(point(px(ox), px(oy + h)));
    for i in 0..display_bins {
        let b0 = bins.get(i * 2).copied().unwrap_or(0) as f32;
        let b1 = bins.get(i * 2 + 1).copied().unwrap_or(0) as f32;
        let avg = (b0 + b1) * 0.5;
        // Perceptual sqrt vertical scaling (matches DevelopHistogram.tsx)
        let norm = (avg / max_val).clamp(0.0, 1.0).sqrt();
        let x = ox + (i as f32 / (display_bins - 1) as f32) * w;
        let y = oy + h - norm * (h - 6.0);
        fill_pb.line_to(point(px(x), px(y)));
        if i == 0 {
            stroke_pb.move_to(point(px(x), px(y)));
        } else {
            stroke_pb.line_to(point(px(x), px(y)));
        }
    }
    fill_pb.line_to(point(px(ox + w), px(oy + h)));
    fill_pb.close();
    if let Ok(path) = fill_pb.build() {
        window.paint_path(path, fill_color);
    }
    if let Ok(path) = stroke_pb.build() {
        window.paint_path(path, stroke_color);
    }
}

fn paint_overlap_luma(
    r: &[u32],
    g: &[u32],
    b: &[u32],
    max_val: f32,
    bounds: gpui::Bounds<gpui::Pixels>,
    window: &mut gpui::Window,
) {
    if max_val <= 0.0 {
        return;
    }
    let ox: f32 = bounds.origin.x.into();
    let oy: f32 = bounds.origin.y.into();
    let w: f32 = bounds.size.width.into();
    let h: f32 = bounds.size.height.into();
    let display_bins = 128usize;
    let mut pb = PathBuilder::fill();
    pb.move_to(point(px(ox), px(oy + h)));
    for i in 0..display_bins {
        let min_c = |idx: usize| {
            let rv = r.get(idx).copied().unwrap_or(0);
            let gv = g.get(idx).copied().unwrap_or(0);
            let bv = b.get(idx).copied().unwrap_or(0);
            rv.min(gv).min(bv) as f32
        };
        let avg = (min_c(i * 2) + min_c(i * 2 + 1)) * 0.5;
        let norm = (avg / max_val).clamp(0.0, 1.0).sqrt();
        let x = ox + (i as f32 / (display_bins - 1) as f32) * w;
        let y = oy + h - norm * (h - 6.0);
        pb.line_to(point(px(x), px(y)));
    }
    pb.line_to(point(px(ox + w), px(oy + h)));
    pb.close();
    if let Ok(path) = pb.build() {
        window.paint_path(path, gpui::rgba(0xe8e4df55));
    }
}

pub fn render_histogram_panel(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Div {
    let hist_opt: Option<DisplayAnalysis> = app.develop.histogram.clone();
    let headroom = app.develop.headroom.clone();
    let clip_open = app.develop.clip_details_open;

    let an = app.workspace.analysis_by_entry_id.get(&app.develop.entry_id);
    let iso_str = an
        .and_then(|a| a.get("iso").and_then(|v| v.as_u64()))
        .map(|v| format!("ISO {v}"))
        .unwrap_or_else(|| "—".into());
    let fl_str = an
        .and_then(|a| a.get("focalLength").and_then(|v| v.as_f64()))
        .map(|v| format!("{v:.0} mm"))
        .unwrap_or_else(|| "—".into());
    let ap_str = an
        .and_then(|a| a.get("aperture").and_then(|v| v.as_f64()))
        .map(|v| format!("f/{v:.1}"))
        .unwrap_or_else(|| "—".into());
    let sh_str = an
        .and_then(|a| a.get("shutterSpeed").and_then(|v| v.as_str()))
        .map(str::to_owned)
        .unwrap_or_else(|| "—".into());
    let has_exif = iso_str != "—" || fl_str != "—" || ap_str != "—" || sh_str != "—";

    let hist_for_paint = hist_opt.clone();

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .w_full()
                .h(px(112.0))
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
                            // Subtle vertical quarter dividers
                            let ox: f32 = bounds.origin.x.into();
                            let oy: f32 = bounds.origin.y.into();
                            let w: f32 = bounds.size.width.into();
                            let h: f32 = bounds.size.height.into();
                            let mut grid = PathBuilder::stroke(px(1.0));
                            for i in 1..4 {
                                let gx = ox + (i as f32 / 4.0) * w;
                                grid.move_to(point(px(gx), px(oy)));
                                grid.line_to(point(px(gx), px(oy + h)));
                            }
                            if let Ok(path) = grid.build() {
                                window.paint_path(path, Theme::border_subtle());
                            }

                            let Some(hist) = &hist_for_paint else {
                                return;
                            };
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
                                gpui::rgba(0xe0555555),
                                gpui::rgba(0xe05555cc),
                                window,
                            );
                            paint_channel_histogram(
                                &hist.histogram.green,
                                scale,
                                bounds,
                                gpui::rgba(0x55c47055),
                                gpui::rgba(0x55c470cc),
                                window,
                            );
                            paint_channel_histogram(
                                &hist.histogram.blue,
                                scale,
                                bounds,
                                gpui::rgba(0x5a9ce055),
                                gpui::rgba(0x5a9ce0cc),
                                window,
                            );
                            paint_overlap_luma(
                                &hist.histogram.red,
                                &hist.histogram.green,
                                &hist.histogram.blue,
                                scale,
                                bounds,
                                window,
                            );
                        },
                    )
                    .size_full(),
                ),
        )
        // 4-column tabular EXIF strip
        .when(has_exif, |el| {
            el.child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(2.0))
                    .text_size(px(10.5))
                    .font_family(Theme::mono_font())
                    .text_color(Theme::text_dim())
                    .child(iso_str)
                    .child(fl_str)
                    .child(ap_str)
                    .child(sh_str),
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
                let row = |ch: &str, sh: u32, hi: u32| {
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(10.0))
                        .font_family(Theme::mono_font())
                        .child(div().w(px(16.0)).text_color(Theme::text_dim()).child(ch.to_owned()))
                        .child(
                            div()
                                .text_color(if sh > 0 { Theme::accent() } else { Theme::text_muted() })
                                .child(format!("{sh} ({:.2}%) sh", pct(sh))),
                        )
                        .child(
                            div()
                                .text_color(if hi > 0 { Theme::red_text() } else { Theme::text_muted() })
                                .child(format!("{hi} ({:.2}%) hi", pct(hi))),
                        )
                };
                el.child(
                    div()
                        .p(px(8.0))
                        .rounded(px(6.0))
                        .bg(Theme::panel_raised())
                        .border_1()
                        .border_color(Theme::border_subtle())
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(row("R", hist.clipping.red.shadows, hist.clipping.red.highlights))
                        .child(row("G", hist.clipping.green.shadows, hist.clipping.green.highlights))
                        .child(row("B", hist.clipping.blue.shadows, hist.clipping.blue.highlights))
                        .child(
                            div()
                                .pt(px(2.0))
                                .text_size(px(10.0))
                                .font_family(Theme::mono_font())
                                .text_color(Theme::text_faint())
                                .child(format!("Samples: {} px", hist.pixel_count)),
                        )
                        .when_some(headroom, |el, hr| {
                            el.child(
                                div()
                                    .text_size(px(10.0))
                                    .font_family(Theme::mono_font())
                                    .text_color(Theme::text_muted())
                                    .child(format!(
                                        "Headroom: p99 +{:.2} EV · max +{:.2} EV ({} px)",
                                        hr.percentile99_stops_above_sdr,
                                        hr.maximum_stops_above_sdr,
                                        hr.sample_count
                                    )),
                            )
                        }),
                )
            })
        })
}

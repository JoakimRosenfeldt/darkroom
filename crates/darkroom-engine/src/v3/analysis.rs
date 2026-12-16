use serde::{Deserialize, Serialize};

const HEADROOM_BINS: usize = 2048;
const MAX_HEADROOM_LINEAR: f64 = 64.0;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelHistogram {
    pub red: Vec<u32>,
    pub green: Vec<u32>,
    pub blue: Vec<u32>,
    pub luminance: Vec<u32>,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelClipping {
    pub shadows: u32,
    pub highlights: u32,
    pub has_shadow_clipping: bool,
    pub has_highlight_clipping: bool,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SdrClipping {
    pub red: ChannelClipping,
    pub green: ChannelClipping,
    pub blue: ChannelClipping,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplayAnalysis {
    pub pixel_count: u32,
    pub bin_count: usize,
    pub histogram: ChannelHistogram,
    pub clipping: SdrClipping,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HdrHeadroomResult {
    pub maximum_linear: f64,
    pub percentile99_linear: f64,
    pub maximum_stops_above_sdr: f64,
    pub percentile99_stops_above_sdr: f64,
    pub sample_count: usize,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoToneValues {
    pub exposure: f64,
    pub contrast: f64,
    pub highlights: f64,
    pub shadows: f64,
    pub whites: f64,
    pub blacks: f64,
    pub vibrance: f64,
    pub saturation: f64,
}

#[derive(Clone, Debug)]
pub enum AutoToneProposal {
    Proposal(AutoToneValues),
    NoResult(&'static str),
}

fn analyze_display_8bit(
    pixels: &[u8],
    width: u32,
    height: u32,
    stride: usize,
    is_bgra: bool,
) -> DisplayAnalysis {
    let w = width as usize;
    let h = height as usize;
    let stride = stride.max(1);
    let mut red = vec![0u32; 256];
    let mut green = vec![0u32; 256];
    let mut blue = vec![0u32; 256];
    let mut luminance = vec![0u32; 256];
    let mut r_sh = 0u32;
    let mut g_sh = 0u32;
    let mut b_sh = 0u32;
    let mut r_hi = 0u32;
    let mut g_hi = 0u32;
    let mut b_hi = 0u32;
    let mut count = 0u32;
    let row_stride = w * 4;
    let col_step = stride * 4;

    for y in (0..h).step_by(stride) {
        let row_start = y * row_stride;
        let row_end = (row_start + row_stride).min(pixels.len());
        let mut off = row_start;
        while off + 3 < row_end {
            let (r, g, b) = if is_bgra {
                (pixels[off + 2], pixels[off + 1], pixels[off])
            } else {
                (pixels[off], pixels[off + 1], pixels[off + 2])
            };
            if r == 0 {
                r_sh += 1;
            } else if r == 255 {
                r_hi += 1;
            }
            if g == 0 {
                g_sh += 1;
            } else if g == 255 {
                g_hi += 1;
            }
            if b == 0 {
                b_sh += 1;
            } else if b == 255 {
                b_hi += 1;
            }
            red[r as usize] += 1;
            green[g as usize] += 1;
            blue[b as usize] += 1;
            let luma = ((r as f32 * 0.2126 + g as f32 * 0.7152 + b as f32 * 0.0722)
                .clamp(0.0, 255.0)) as usize;
            luminance[luma.min(255)] += 1;
            count += 1;
            off += col_step;
        }
    }

    DisplayAnalysis {
        pixel_count: count,
        bin_count: 256,
        histogram: ChannelHistogram {
            red,
            green,
            blue,
            luminance,
        },
        clipping: SdrClipping {
            red: ChannelClipping {
                shadows: r_sh,
                highlights: r_hi,
                has_shadow_clipping: r_sh > 0,
                has_highlight_clipping: r_hi > 0,
            },
            green: ChannelClipping {
                shadows: g_sh,
                highlights: g_hi,
                has_shadow_clipping: g_sh > 0,
                has_highlight_clipping: g_hi > 0,
            },
            blue: ChannelClipping {
                shadows: b_sh,
                highlights: b_hi,
                has_shadow_clipping: b_sh > 0,
                has_highlight_clipping: b_hi > 0,
            },
        },
    }
}

pub fn analyze_display_rgba8(
    pixels: &[u8],
    width: u32,
    height: u32,
    sampled: bool,
) -> DisplayAnalysis {
    let stride = if sampled {
        (((width as f64 * height as f64) / 16_384.0).sqrt().ceil() as usize).max(1)
    } else {
        1
    };
    analyze_display_8bit(pixels, width, height, stride, false)
}

pub fn analyze_display_bgra8(
    pixels: &[u8],
    width: u32,
    height: u32,
    sampled: bool,
) -> DisplayAnalysis {
    let stride = if sampled {
        (((width as f64 * height as f64) / 16_384.0).sqrt().ceil() as usize).max(1)
    } else {
        1
    };
    analyze_display_8bit(pixels, width, height, stride, true)
}

pub fn analyze_scene_headroom(rgba32f: &[f32]) -> Option<HdrHeadroomResult> {
    if rgba32f.len() < 4 {
        return None;
    }
    let mut bins = vec![0u32; HEADROOM_BINS];
    let mut max_lin = 0.0f64;
    let mut count = 0usize;
    for px in rgba32f.chunks_exact(4) {
        if px[3] <= 0.0 {
            continue;
        }
        let luma = (px[0] as f64) * 0.2126 + (px[1] as f64) * 0.7152 + (px[2] as f64) * 0.0722;
        if !luma.is_finite() || luma < 0.0 {
            continue;
        }
        if luma > max_lin {
            max_lin = luma;
        }
        let b = ((luma.clamp(0.0, MAX_HEADROOM_LINEAR) / MAX_HEADROOM_LINEAR)
            * HEADROOM_BINS as f64) as usize;
        bins[b.min(HEADROOM_BINS - 1)] += 1;
        count += 1;
    }
    if count == 0 {
        return None;
    }
    let target = (count as f64) * 0.99;
    let mut acc = 0.0;
    let mut p99 = max_lin;
    for (idx, &c) in bins.iter().enumerate() {
        acc += c as f64;
        if acc >= target {
            p99 = ((idx as f64 + 0.5) / HEADROOM_BINS as f64) * MAX_HEADROOM_LINEAR;
            break;
        }
    }
    Some(HdrHeadroomResult {
        maximum_linear: max_lin,
        percentile99_linear: p99,
        maximum_stops_above_sdr: max_lin.max(1.0).log2().max(0.0),
        percentile99_stops_above_sdr: p99.max(1.0).log2().max(0.0),
        sample_count: count,
    })
}

fn percentile(bins: &[u32], total: u64, frac: f64) -> f64 {
    let target = total as f64 * frac.clamp(0.0, 1.0);
    let mut acc = 0.0;
    for (idx, &c) in bins.iter().enumerate() {
        acc += c as f64;
        if acc >= target {
            return (idx as f64 + 0.5) / bins.len() as f64;
        }
    }
    1.0
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

pub fn analyze_tone_input_and_propose_auto_tone(rgba32f: &[f32]) -> AutoToneProposal {
    const BINS: usize = 1024;
    let mut bins = vec![0u32; BINS];
    let mut count = 0u64;
    let mut sat_sum = 0.0f64;

    for px in rgba32f.chunks_exact(4) {
        if px[3] <= 0.0 {
            continue;
        }
        let r = (px[0] as f64).clamp(0.0, 1.0);
        let g = (px[1] as f64).clamp(0.0, 1.0);
        let b = (px[2] as f64).clamp(0.0, 1.0);
        let luma = (r * 0.2126 + g * 0.7152 + b * 0.0722).clamp(0.0, 1.0);
        let bin = ((luma * BINS as f64) as usize).min(BINS - 1);
        bins[bin] += 1;
        sat_sum += r.max(g).max(b) - r.min(g).min(b);
        count += 1;
    }
    if count == 0 {
        return AutoToneProposal::NoResult("empty");
    }
    let black_pt = percentile(&bins, count, 0.01);
    let shadow_pt = percentile(&bins, count, 0.10);
    let median = percentile(&bins, count, 0.50);
    let highlight_pt = percentile(&bins, count, 0.90);
    let white_pt = percentile(&bins, count, 0.99);
    if white_pt <= black_pt + 1e-5 {
        return AutoToneProposal::NoResult("empty");
    }
    let mean_sat = (sat_sum / count as f64).clamp(0.0, 1.0);
    let clipped_sh = bins[0] as f64 / count as f64;
    let clipped_hi = bins[BINS - 1] as f64 / count as f64;

    const TARGET_MEDIAN: f64 = 0.21;
    const TARGET_HIGHLIGHT: f64 = 0.76;
    const TARGET_WHITE: f64 = 0.97;

    let median_ev = (TARGET_MEDIAN / median.max(0.02)).log2();
    let hi_ev = (TARGET_HIGHLIGHT / highlight_pt.max(0.08)).log2();
    let white_ev = (TARGET_WHITE / white_pt.max(0.10)).log2();
    let upper_ev = (hi_ev + 0.25).min(white_ev + 0.2);
    let lower_ev = (hi_ev - 0.5).min(upper_ev);
    let exposure = median_ev.clamp(lower_ev, upper_ev).clamp(-1.5, 2.0);
    let gain = 2.0_f64.powf(exposure);

    let adj_shadow = shadow_pt * gain;
    let adj_highlight = highlight_pt * gain;
    let adj_black = black_pt * gain;
    let adj_white = white_pt * gain;

    let contrast = (4.0 + (0.55 - (highlight_pt - shadow_pt) * gain).max(0.0) * 50.0).clamp(4.0, 18.0);
    let shadows = ((0.035 - adj_shadow) * 160.0 + clipped_sh * 20.0).clamp(-12.0, 15.0);
    let highlights = ((TARGET_HIGHLIGHT - adj_highlight) * 100.0 - clipped_hi * 25.0).clamp(-25.0, 20.0);
    let blacks = ((0.008 - adj_black) * 400.0 + clipped_sh * 50.0).clamp(-15.0, 15.0);
    let whites = ((1.0 - adj_white) * 80.0 - clipped_hi * 30.0).clamp(-8.0, 8.0);
    let vibrance = ((0.28 - mean_sat) * 35.0).clamp(0.0, 10.0);

    AutoToneProposal::Proposal(AutoToneValues {
        exposure: round3(exposure),
        contrast: round3(contrast),
        highlights: round3(highlights),
        shadows: round3(shadows),
        whites: round3(whites),
        blacks: round3(blacks),
        vibrance: round3(vibrance),
        saturation: 0.0,
    })
}

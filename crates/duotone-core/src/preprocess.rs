//! High-performance zero-`powf`-per-pixel photo preprocessing pipeline.
//!
//! Uses precomputed 4096-entry `ToneLut` and 256-entry fixed-point `ChannelLuts`,
//! mode-aware scalar-only buffers (skipping `grid_rgb` completely for Duotone & Multi-Tone),
//! O(1) sliding-window separable 3-pass box blur (reusing scratch, zero per-pass allocation),
//! and parallel row strips on the persistent `pool` worker pool.

use crate::color::{linear_to_srgb, normalize_channel_mix, srgb_to_linear_lut};
use crate::config::{AlphaMode, ColorMode, DitherConfig, PhotoAdjustments};
use crate::pool;

pub const TONE_LUT_LEN: usize = 4096;

/// Reusable scratch buffers to avoid per-frame heap churn during live playback.
#[derive(Clone, Debug, Default)]
pub struct DitherScratch {
    /// Intermediate RGB buffer at full input resolution (only used for RGB blur).
    pub blur_src: Vec<f32>,
    pub blur_tmp: Vec<f32>,
    pub blur_pass: Vec<f32>,
    /// Intermediate scalar luminance buffers (1-channel blur, 3× faster & 3× smaller).
    pub blur_s_a: Vec<f32>,
    pub blur_s_b: Vec<f32>,
    pub blur_s_tmp: Vec<f32>,
    /// Downsampled float RGB buffer at `(grid_w * grid_h * 3)` (RGB mode only).
    pub grid_rgb: Vec<f32>,
    /// Downsampled float alpha buffer at `(grid_w * grid_h)` (PreserveAlpha only).
    pub grid_alpha: Vec<f32>,
    /// Downsampled luminance buffer at `(grid_w * grid_h)`.
    pub grid_luma: Vec<f32>,
    /// Secondary buffer for 3×3 unsharp sharpen (RGB or scalar).
    pub sharp_tmp: Vec<f32>,
    /// Error diffusion scratch (`f32`, compact rolling 4-row ring buffers).
    pub err_a: Vec<f32>,
    pub err_b: Vec<f32>,
    pub err_c: Vec<f32>,
    /// Quantized macro grid RGB output (`grid_w * grid_h * 3`, RGB / alpha-preserve mode).
    pub out_grid_rgb: Vec<u8>,
    /// Quantized macro grid palette indices (`grid_w * grid_h`), used for 1/2/4-bit PLTE PNG & GIF.
    pub out_grid_idx: Vec<u8>,
    /// Compact cached Hilbert flat pixel indices (`y * gw + x`, 4 bytes/px).
    pub hilbert_idx_cache: Vec<u32>,
    pub last_hilbert_idx_dim: (usize, usize),
    /// Cached tone LUT so unchanged sliders cost 0 ns to rebuild.
    tone_lut: Option<(PhotoAdjustments, Box<ToneLut>)>,
}

impl DitherScratch {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get_tone_lut(&mut self, photo: &PhotoAdjustments) -> &ToneLut {
        let needs_rebuild = match self.tone_lut {
            Some((ref prev, _)) => prev != photo,
            None => true,
        };
        if needs_rebuild {
            let lut = Box::new(ToneLut::build(photo));
            self.tone_lut = Some((photo.clone(), lut));
        }
        &self.tone_lut.as_ref().unwrap().1
    }
}

/// Precomputed 4096-entry transfer curve LUT (eliminates ALL per-pixel `powf`/`exp`/`log`).
#[derive(Clone, Debug)]
pub struct ToneLut {
    pub f: [f32; TONE_LUT_LEN],
    pub u16_vals: [u16; TONE_LUT_LEN],
    pub bp_norm: f32,
    pub wp_norm: f32,
}

impl ToneLut {
    pub fn build(photo: &PhotoAdjustments) -> Self {
        let use_linear = photo.linear_light;
        let mut f = [0.0f32; TONE_LUT_LEN];
        let mut u16_vals = [0u16; TONE_LUT_LEN];
        let inv_max = 1.0f32 / (TONE_LUT_LEN - 1) as f32;

        for i in 0..TONE_LUT_LEN {
            let mut v = apply_tone_curve(i as f32 * inv_max, photo);
            if use_linear {
                v = linear_to_srgb(v);
            }
            v = v.clamp(0.0, 1.0);
            f[i] = v;
            u16_vals[i] = (v * 65535.0 + 0.5).floor().clamp(0.0, 65535.0) as u16;
        }
        Self {
            f,
            u16_vals,
            bp_norm: photo.black_point.clamp(0.0, 95.0) / 100.0,
            wp_norm: photo.white_point.clamp(5.0, 100.0) / 100.0,
        }
    }

    #[inline]
    pub fn eval_f32(&self, v: f32) -> f32 {
        let idx = ((v.clamp(0.0, 1.0) * (TONE_LUT_LEN - 1) as f32) + 0.5) as usize;
        self.f[idx.min(TONE_LUT_LEN - 1)]
    }
}

/// Precomputed 256-entry fixed-point channel luminance LUTs.
/// Maps `(r, g, b)` directly to a `0..=4095` `ToneLut` index using integer multiply-free math!
#[derive(Clone, Debug)]
pub struct ChannelLuts {
    pub r_fp: [i32; 256],
    pub g_fp: [i32; 256],
    pub b_fp: [i32; 256],
    pub r_f: [f32; 256],
    pub g_f: [f32; 256],
    pub b_f: [f32; 256],
    pub weights: [f32; 3],
    pub paper_luma: f32,
}

impl ChannelLuts {
    pub fn build(cfg: &DitherConfig) -> Self {
        let photo = &cfg.photo;
        let weights = if photo.use_channel_mix {
            normalize_channel_mix(photo.channel_mix)
        } else {
            [0.2126, 0.7152, 0.0722]
        };
        let use_linear = photo.linear_light;
        let lin = srgb_to_linear_lut();
        let scale_fp = 4095.0f32 * 16384.0f32;

        let mut r_fp = [0i32; 256];
        let mut g_fp = [0i32; 256];
        let mut b_fp = [0i32; 256];
        let mut r_f = [0.0f32; 256];
        let mut g_f = [0.0f32; 256];
        let mut b_f = [0.0f32; 256];

        for i in 0..256 {
            let base = if use_linear {
                lin[i]
            } else {
                i as f32 * (1.0 / 255.0)
            };
            r_f[i] = base * weights[0];
            g_f[i] = base * weights[1];
            b_f[i] = base * weights[2];
            r_fp[i] = (r_f[i] * scale_fp).round() as i32;
            g_fp[i] = (g_f[i] * scale_fp).round() as i32;
            b_fp[i] = (b_f[i] * scale_fp).round() as i32;
        }

        let paper = cfg.color_mode.paper_color();
        let paper_luma =
            (r_f[paper.r as usize] + g_f[paper.g as usize] + b_f[paper.b as usize]).clamp(0.0, 1.0);

        Self {
            r_fp,
            g_fp,
            b_fp,
            r_f,
            g_f,
            b_f,
            weights,
            paper_luma,
        }
    }

    #[inline]
    pub fn luma_lut_idx(&self, r: u8, g: u8, b: u8) -> usize {
        let sum = (self.r_fp[r as usize] + self.g_fp[g as usize] + self.b_fp[b as usize]) >> 14;
        sum.clamp(0, (TONE_LUT_LEN - 1) as i32) as usize
    }

    #[inline]
    pub fn luma_f32(&self, r: u8, g: u8, b: u8) -> f32 {
        (self.r_f[r as usize] + self.g_f[g as usize] + self.b_f[b as usize]).clamp(0.0, 1.0)
    }
}

/// Applies the full tone curve to a normalized value `v` in `[0.0, 1.0]`.
/// Used exclusively to populate the 4096-entry `ToneLut` (never called per pixel!).
#[inline]
pub fn apply_tone_curve(mut v: f32, photo: &PhotoAdjustments) -> f32 {
    if photo.exposure.abs() > 1e-4 {
        v *= 2.0f32.powf(photo.exposure);
    }
    v = v.clamp(0.0, 1.0);

    if photo.shadows.abs() > 1e-4 {
        let s = photo.shadows / 100.0;
        let mask = (1.0 - v) * (1.0 - v);
        v += s * 0.45 * mask;
    }
    if photo.highlights.abs() > 1e-4 {
        let h = photo.highlights / 100.0;
        let mask = v * v;
        v += h * 0.45 * mask;
    }
    v = v.clamp(0.0, 1.0);

    if photo.brightness.abs() > 1e-4 {
        v += photo.brightness / 200.0;
    }
    v = v.clamp(0.0, 1.0);

    if photo.contrast.abs() > 1e-4 {
        let c = (photo.contrast / 100.0).clamp(-1.0, 1.0);
        let factor = (1.0 + c) / (1.0 - c * 0.92).max(0.08);
        v = (v - 0.5) * factor + 0.5;
    }
    v = v.clamp(0.0, 1.0);

    if (photo.gamma - 1.0).abs() > 1e-4 {
        let g = photo.gamma.clamp(0.10, 5.0);
        v = v.powf(1.0 / g);
    }

    if photo.bias.abs() > 1e-4 {
        v += photo.bias / 200.0;
    }
    v = v.clamp(0.0, 1.0);

    if photo.invert {
        v = 1.0 - v;
    }

    let bp = photo.black_point.clamp(0.0, 95.0) / 100.0;
    let wp = photo.white_point.clamp(5.0, 100.0) / 100.0;
    if wp > bp + 1e-4 && (bp > 0.0 || wp < 1.0) {
        if v <= bp {
            return 0.0;
        }
        if v >= wp {
            return 1.0;
        }
        v = (v - bp) / (wp - bp);
    }

    v.clamp(0.0, 1.0)
}

/// Computes `grid_luma` (and `grid_rgb` / `grid_alpha` ONLY when required by the active mode).
pub fn prepare_grid(
    src_rgba: &[u8],
    in_w: usize,
    in_h: usize,
    grid_w: usize,
    grid_h: usize,
    cfg: &DitherConfig,
    scratch: &mut DitherScratch,
) {
    let need_rgb = matches!(cfg.color_mode, ColorMode::RgbChannels { .. });
    let need_alpha = matches!(cfg.alpha_mode, AlphaMode::PreserveAlpha);
    prepare_grid_ex(
        src_rgba, in_w, in_h, grid_w, grid_h, cfg, need_rgb, need_alpha, scratch,
    );
}

/// Mode-aware preprocessing entry point used by fast dither paths.
#[allow(clippy::too_many_arguments)]
pub fn prepare_grid_ex(
    src_rgba: &[u8],
    in_w: usize,
    in_h: usize,
    grid_w: usize,
    grid_h: usize,
    cfg: &DitherConfig,
    need_rgb: bool,
    need_alpha: bool,
    scratch: &mut DitherScratch,
) {
    let photo = &cfg.photo;
    let use_linear = photo.linear_light;
    let gcount = grid_w * grid_h;
    let blur_active = photo.blur > 0.5 && in_w >= 3 && in_h >= 3;
    let sharpen_active = photo.sharpen > 0.5 && grid_w >= 3 && grid_h >= 3;
    let flatten = matches!(cfg.alpha_mode, AlphaMode::FlattenToPaper);
    let paper = cfg.color_mode.paper_color();

    let ch_luts = ChannelLuts::build(cfg);
    let tone = scratch.get_tone_lut(photo).clone();

    if need_alpha {
        scratch.grid_alpha.resize(gcount, 1.0);
        downsample_alpha_only(
            src_rgba,
            in_w,
            in_h,
            &mut scratch.grid_alpha[..gcount],
            grid_w,
            grid_h,
        );
    }

    if !need_rgb {
        // Fast scalar-only path for 1-Bit Duotone and Multi-Tone Palette modes!
        // Skips `grid_rgb` allocation and processing completely.
        scratch.grid_luma.resize(gcount, 0.0);

        if blur_active {
            let full = in_w * in_h;
            scratch.blur_s_a.resize(full, 0.0);
            scratch.blur_s_b.resize(full, 0.0);
            scratch.blur_s_tmp.resize(full, 0.0);

            let paper_l = ch_luts.paper_luma;
            pool::parallel_rows_mut(&mut scratch.blur_s_a[..full], in_w, 16, |y0, dst_chunk| {
                let rows = dst_chunk.len() / in_w;
                let src_base = y0 * in_w * 4;
                let src_slice = &src_rgba[src_base..src_base + rows * in_w * 4];
                for (i, px) in src_slice.as_chunks::<4>().0.iter().enumerate() {
                    let mut l = ch_luts.luma_f32(px[0], px[1], px[2]);
                    if flatten && px[3] < 255 {
                        let a = px[3] as f32 * (1.0 / 255.0);
                        l = l * a + paper_l * (1.0 - a);
                    }
                    dst_chunk[i] = l;
                }
            });

            let radius = ((photo.blur / 100.0) * 6.0).round().max(1.0) as usize;
            // Two O(1) sliding-window separable box blur passes approximate a smooth Gaussian.
            for _ in 0..2 {
                separable_box_blur_1ch(
                    &scratch.blur_s_a[..full],
                    &mut scratch.blur_s_tmp[..full],
                    &mut scratch.blur_s_b[..full],
                    in_w,
                    in_h,
                    radius,
                );
                std::mem::swap(&mut scratch.blur_s_a, &mut scratch.blur_s_b);
            }

            if grid_w == in_w && grid_h == in_h {
                scratch.grid_luma[..gcount].copy_from_slice(&scratch.blur_s_a[..gcount]);
            } else {
                area_downsample_1ch_f32(
                    &scratch.blur_s_a[..full],
                    in_w,
                    in_h,
                    &mut scratch.grid_luma[..gcount],
                    grid_w,
                    grid_h,
                );
            }
        } else {
            // Fused RGBA -> Luminance + Area Downsample directly into `grid_luma`!
            if grid_w == in_w && grid_h == in_h {
                let paper_l = ch_luts.paper_luma;
                let lut_f = &tone.f;
                let direct_tone = !sharpen_active;
                pool::parallel_rows_mut(
                    &mut scratch.grid_luma[..gcount],
                    in_w,
                    16,
                    |y0, dst_chunk| {
                        let rows = dst_chunk.len() / in_w;
                        let src_base = y0 * in_w * 4;
                        let src_slice = &src_rgba[src_base..src_base + rows * in_w * 4];
                        if direct_tone {
                            for (i, px) in src_slice.as_chunks::<4>().0.iter().enumerate() {
                                let idx = if flatten && px[3] < 255 {
                                    let a = px[3] as f32 * (1.0 / 255.0);
                                    let l = ch_luts.luma_f32(px[0], px[1], px[2]) * a
                                        + paper_l * (1.0 - a);
                                    ((l * (TONE_LUT_LEN - 1) as f32) + 0.5) as usize
                                } else {
                                    ch_luts.luma_lut_idx(px[0], px[1], px[2])
                                };
                                dst_chunk[i] = lut_f[idx.min(TONE_LUT_LEN - 1)];
                            }
                        } else {
                            for (i, px) in src_slice.as_chunks::<4>().0.iter().enumerate() {
                                let mut l = ch_luts.luma_f32(px[0], px[1], px[2]);
                                if flatten && px[3] < 255 {
                                    let a = px[3] as f32 * (1.0 / 255.0);
                                    l = l * a + paper_l * (1.0 - a);
                                }
                                dst_chunk[i] = l;
                            }
                        }
                    },
                );
                if direct_tone {
                    return;
                }
            } else {
                area_downsample_luma_u8(
                    src_rgba,
                    in_w,
                    in_h,
                    &mut scratch.grid_luma[..gcount],
                    grid_w,
                    grid_h,
                    &ch_luts,
                    flatten,
                );
            }
        }

        if sharpen_active {
            let amt = (photo.sharpen / 100.0) * 1.6;
            scratch.sharp_tmp.resize(gcount, 0.0);
            unsharp_3x3_1ch(
                &scratch.grid_luma[..gcount],
                &mut scratch.sharp_tmp[..gcount],
                grid_w,
                grid_h,
                amt,
            );
            std::mem::swap(&mut scratch.grid_luma, &mut scratch.sharp_tmp);
        }

        // Apply 4096-entry ToneLut in parallel (zero powf!).
        pool::parallel_rows_mut(
            &mut scratch.grid_luma[..gcount],
            grid_w,
            16,
            |_y0, chunk| {
                for v in chunk.iter_mut() {
                    *v = tone.eval_f32(*v);
                }
            },
        );
        return;
    }

    // --- RGB Per-Channel Mode Path ---
    scratch.grid_rgb.resize(gcount * 3, 0.0);
    let lin = srgb_to_linear_lut();
    let pr = if use_linear {
        lin[paper.r as usize]
    } else {
        paper.r as f32 * (1.0 / 255.0)
    };
    let pg = if use_linear {
        lin[paper.g as usize]
    } else {
        paper.g as f32 * (1.0 / 255.0)
    };
    let pb = if use_linear {
        lin[paper.b as usize]
    } else {
        paper.b as f32 * (1.0 / 255.0)
    };

    if blur_active {
        let total = in_w * in_h * 3;
        scratch.blur_src.resize(total, 0.0);
        scratch.blur_tmp.resize(total, 0.0);
        scratch.blur_pass.resize(total, 0.0);

        pool::parallel_rows_mut(
            &mut scratch.blur_src[..total],
            in_w * 3,
            16,
            |y0, dst_chunk| {
                let rows = dst_chunk.len() / (in_w * 3);
                let src_base = y0 * in_w * 4;
                let src_slice = &src_rgba[src_base..src_base + rows * in_w * 4];
                for (i, px) in src_slice.as_chunks::<4>().0.iter().enumerate() {
                    let (mut r, mut g, mut b) = if use_linear {
                        (
                            lin[px[0] as usize],
                            lin[px[1] as usize],
                            lin[px[2] as usize],
                        )
                    } else {
                        (
                            px[0] as f32 * (1.0 / 255.0),
                            px[1] as f32 * (1.0 / 255.0),
                            px[2] as f32 * (1.0 / 255.0),
                        )
                    };
                    if flatten && px[3] < 255 {
                        let a = px[3] as f32 * (1.0 / 255.0);
                        let ia = 1.0 - a;
                        r = r * a + pr * ia;
                        g = g * a + pg * ia;
                        b = b * a + pb * ia;
                    }
                    dst_chunk[i * 3] = r;
                    dst_chunk[i * 3 + 1] = g;
                    dst_chunk[i * 3 + 2] = b;
                }
            },
        );

        let radius = ((photo.blur / 100.0) * 6.0).round().max(1.0) as usize;
        for _ in 0..2 {
            separable_box_blur_3ch(
                &scratch.blur_src[..total],
                &mut scratch.blur_pass[..total],
                &mut scratch.blur_tmp[..total],
                in_w,
                in_h,
                radius,
            );
            std::mem::swap(&mut scratch.blur_src, &mut scratch.blur_tmp);
        }

        if grid_w == in_w && grid_h == in_h {
            scratch.grid_rgb[..gcount * 3].copy_from_slice(&scratch.blur_src[..gcount * 3]);
        } else {
            area_downsample_3ch_f32(
                &scratch.blur_src[..total],
                in_w,
                in_h,
                &mut scratch.grid_rgb[..gcount * 3],
                grid_w,
                grid_h,
            );
        }
    } else if grid_w == in_w && grid_h == in_h {
        pool::parallel_rows_mut(
            &mut scratch.grid_rgb[..gcount * 3],
            grid_w * 3,
            16,
            |y0, dst_chunk| {
                let rows = dst_chunk.len() / (grid_w * 3);
                let src_base = y0 * in_w * 4;
                let src_slice = &src_rgba[src_base..src_base + rows * in_w * 4];
                for (i, px) in src_slice.as_chunks::<4>().0.iter().enumerate() {
                    let (mut r, mut g, mut b) = if use_linear {
                        (
                            lin[px[0] as usize],
                            lin[px[1] as usize],
                            lin[px[2] as usize],
                        )
                    } else {
                        (
                            px[0] as f32 * (1.0 / 255.0),
                            px[1] as f32 * (1.0 / 255.0),
                            px[2] as f32 * (1.0 / 255.0),
                        )
                    };
                    if flatten && px[3] < 255 {
                        let a = px[3] as f32 * (1.0 / 255.0);
                        let ia = 1.0 - a;
                        r = r * a + pr * ia;
                        g = g * a + pg * ia;
                        b = b * a + pb * ia;
                    }
                    dst_chunk[i * 3] = r;
                    dst_chunk[i * 3 + 1] = g;
                    dst_chunk[i * 3 + 2] = b;
                }
            },
        );
    } else {
        area_downsample_rgb_u8(
            src_rgba,
            in_w,
            in_h,
            &mut scratch.grid_rgb[..gcount * 3],
            grid_w,
            grid_h,
            pr,
            pg,
            pb,
            flatten,
            use_linear,
        );
    }

    if sharpen_active {
        let amt = (photo.sharpen / 100.0) * 1.6;
        scratch.sharp_tmp.resize(gcount * 3, 0.0);
        unsharp_3x3_3ch(
            &scratch.grid_rgb[..gcount * 3],
            &mut scratch.sharp_tmp[..gcount * 3],
            grid_w,
            grid_h,
            amt,
        );
        std::mem::swap(&mut scratch.grid_rgb, &mut scratch.sharp_tmp);
    }

    let sat_opt = match cfg.color_mode {
        ColorMode::RgbChannels { saturation, .. } if (saturation - 100.0).abs() > 0.25 => {
            Some(saturation.clamp(0.0, 200.0) / 100.0)
        }
        _ => None,
    };

    pool::parallel_rows_mut(
        &mut scratch.grid_rgb[..gcount * 3],
        grid_w * 3,
        16,
        |_y0, chunk| {
            for px in chunk.as_chunks_mut::<3>().0.iter_mut() {
                let mut r = tone.eval_f32(px[0]);
                let mut g = tone.eval_f32(px[1]);
                let mut b = tone.eval_f32(px[2]);
                if let Some(sat) = sat_opt {
                    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                    r = (y + (r - y) * sat).clamp(0.0, 1.0);
                    g = (y + (g - y) * sat).clamp(0.0, 1.0);
                    b = (y + (b - y) * sat).clamp(0.0, 1.0);
                }
                px[0] = r;
                px[1] = g;
                px[2] = b;
            }
        },
    );
}

fn downsample_alpha_only(
    src: &[u8],
    in_w: usize,
    in_h: usize,
    dst: &mut [f32],
    grid_w: usize,
    grid_h: usize,
) {
    let sx_scale = in_w as f64 / grid_w as f64;
    let sy_scale = in_h as f64 / grid_h as f64;
    pool::parallel_rows_mut(dst, grid_w, 16, |y0, chunk| {
        let rows = chunk.len() / grid_w;
        for ly in 0..rows {
            let gy = y0 + ly;
            let sy0 = (gy as f64 * sy_scale).floor() as usize;
            let sy1 = (((gy + 1) as f64 * sy_scale).ceil() as usize).clamp(sy0 + 1, in_h);
            for gx in 0..grid_w {
                let sx0 = (gx as f64 * sx_scale).floor() as usize;
                let sx1 = (((gx + 1) as f64 * sx_scale).ceil() as usize).clamp(sx0 + 1, in_w);
                let mut acc = 0u32;
                let mut cnt = 0u32;
                for sy in sy0..sy1 {
                    let row = sy * in_w;
                    for sx in sx0..sx1 {
                        acc += src[(row + sx) * 4 + 3] as u32;
                        cnt += 1;
                    }
                }
                chunk[ly * grid_w + gx] = acc as f32 / (cnt.max(1) * 255) as f32;
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn area_downsample_luma_u8(
    src: &[u8],
    in_w: usize,
    in_h: usize,
    dst_luma: &mut [f32],
    grid_w: usize,
    grid_h: usize,
    luts: &ChannelLuts,
    flatten: bool,
) {
    let sx_scale = in_w as f64 / grid_w as f64;
    let sy_scale = in_h as f64 / grid_h as f64;
    let paper_l = luts.paper_luma;
    let rf = &luts.r_f;
    let gf = &luts.g_f;
    let bf = &luts.b_f;

    // Fast path for exact integer factor downsampling (2×, 3×, 4×).
    let int_x = in_w / grid_w;
    let int_y = in_h / grid_h;
    let exact_int =
        int_x == int_y && int_x >= 2 && grid_w * int_x == in_w && grid_h * int_y == in_h;

    pool::parallel_rows_mut(dst_luma, grid_w, 16, |y0, chunk| {
        let rows = chunk.len() / grid_w;
        for ly in 0..rows {
            let gy = y0 + ly;
            let (sy0, sy1) = if exact_int {
                (gy * int_y, (gy + 1) * int_y)
            } else {
                let s0 = (gy as f64 * sy_scale).floor() as usize;
                let s1 = (((gy + 1) as f64 * sy_scale).ceil() as usize).clamp(s0 + 1, in_h);
                (s0, s1)
            };
            let out_row = &mut chunk[ly * grid_w..(ly + 1) * grid_w];

            for (gx, slot) in out_row.iter_mut().enumerate() {
                let (sx0, sx1) = if exact_int {
                    (gx * int_x, (gx + 1) * int_x)
                } else {
                    let s0 = (gx as f64 * sx_scale).floor() as usize;
                    let s1 = (((gx + 1) as f64 * sx_scale).ceil() as usize).clamp(s0 + 1, in_w);
                    (s0, s1)
                };

                let mut acc = 0.0f32;
                for sy in sy0..sy1 {
                    let p0 = (sy * in_w + sx0) * 4;
                    let p1 = (sy * in_w + sx1) * 4;
                    for px in src[p0..p1].as_chunks::<4>().0 {
                        let mut l = rf[px[0] as usize] + gf[px[1] as usize] + bf[px[2] as usize];
                        if flatten && px[3] < 255 {
                            let a = px[3] as f32 * (1.0 / 255.0);
                            l = l * a + paper_l * (1.0 - a);
                        }
                        acc += l;
                    }
                }
                let cnt = ((sy1 - sy0) * (sx1 - sx0)).max(1) as f32;
                *slot = (acc / cnt).clamp(0.0, 1.0);
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn area_downsample_rgb_u8(
    src: &[u8],
    in_w: usize,
    in_h: usize,
    dst_rgb: &mut [f32],
    grid_w: usize,
    grid_h: usize,
    pr: f32,
    pg: f32,
    pb: f32,
    flatten: bool,
    use_linear: bool,
) {
    let lut = srgb_to_linear_lut();
    let sx_scale = in_w as f64 / grid_w as f64;
    let sy_scale = in_h as f64 / grid_h as f64;
    let stride = grid_w * 3;

    pool::parallel_rows_mut(dst_rgb, stride, 16, |y0, chunk| {
        let rows = chunk.len() / stride;
        for ly in 0..rows {
            let gy = y0 + ly;
            let sy0 = (gy as f64 * sy_scale).floor() as usize;
            let sy1 = (((gy + 1) as f64 * sy_scale).ceil() as usize).clamp(sy0 + 1, in_h);
            for gx in 0..grid_w {
                let sx0 = (gx as f64 * sx_scale).floor() as usize;
                let sx1 = (((gx + 1) as f64 * sx_scale).ceil() as usize).clamp(sx0 + 1, in_w);
                let mut ar = 0.0f32;
                let mut ag = 0.0f32;
                let mut ab = 0.0f32;
                for sy in sy0..sy1 {
                    let p0 = (sy * in_w + sx0) * 4;
                    let p1 = (sy * in_w + sx1) * 4;
                    for px in src[p0..p1].as_chunks::<4>().0 {
                        let (mut r, mut g, mut b) = if use_linear {
                            (
                                lut[px[0] as usize],
                                lut[px[1] as usize],
                                lut[px[2] as usize],
                            )
                        } else {
                            (
                                px[0] as f32 * (1.0 / 255.0),
                                px[1] as f32 * (1.0 / 255.0),
                                px[2] as f32 * (1.0 / 255.0),
                            )
                        };
                        if flatten && px[3] < 255 {
                            let a = px[3] as f32 * (1.0 / 255.0);
                            let ia = 1.0 - a;
                            r = r * a + pr * ia;
                            g = g * a + pg * ia;
                            b = b * a + pb * ia;
                        }
                        ar += r;
                        ag += g;
                        ab += b;
                    }
                }
                let inv = 1.0 / ((sy1 - sy0) * (sx1 - sx0)).max(1) as f32;
                let oi = (ly * grid_w + gx) * 3;
                chunk[oi] = ar * inv;
                chunk[oi + 1] = ag * inv;
                chunk[oi + 2] = ab * inv;
            }
        }
    });
}

fn area_downsample_1ch_f32(
    src: &[f32],
    in_w: usize,
    in_h: usize,
    dst: &mut [f32],
    grid_w: usize,
    grid_h: usize,
) {
    let sx_scale = in_w as f64 / grid_w as f64;
    let sy_scale = in_h as f64 / grid_h as f64;
    pool::parallel_rows_mut(dst, grid_w, 16, |y0, chunk| {
        let rows = chunk.len() / grid_w;
        for ly in 0..rows {
            let gy = y0 + ly;
            let sy0 = (gy as f64 * sy_scale).floor() as usize;
            let sy1 = (((gy + 1) as f64 * sy_scale).ceil() as usize).clamp(sy0 + 1, in_h);
            for gx in 0..grid_w {
                let sx0 = (gx as f64 * sx_scale).floor() as usize;
                let sx1 = (((gx + 1) as f64 * sx_scale).ceil() as usize).clamp(sx0 + 1, in_w);
                let mut acc = 0.0f32;
                for sy in sy0..sy1 {
                    let r0 = sy * in_w + sx0;
                    let r1 = sy * in_w + sx1;
                    for &v in &src[r0..r1] {
                        acc += v;
                    }
                }
                chunk[ly * grid_w + gx] = acc / ((sy1 - sy0) * (sx1 - sx0)).max(1) as f32;
            }
        }
    });
}

fn area_downsample_3ch_f32(
    src: &[f32],
    in_w: usize,
    in_h: usize,
    dst: &mut [f32],
    grid_w: usize,
    grid_h: usize,
) {
    let sx_scale = in_w as f64 / grid_w as f64;
    let sy_scale = in_h as f64 / grid_h as f64;
    let stride = grid_w * 3;
    pool::parallel_rows_mut(dst, stride, 16, |y0, chunk| {
        let rows = chunk.len() / stride;
        for ly in 0..rows {
            let gy = y0 + ly;
            let sy0 = (gy as f64 * sy_scale).floor() as usize;
            let sy1 = (((gy + 1) as f64 * sy_scale).ceil() as usize).clamp(sy0 + 1, in_h);
            for gx in 0..grid_w {
                let sx0 = (gx as f64 * sx_scale).floor() as usize;
                let sx1 = (((gx + 1) as f64 * sx_scale).ceil() as usize).clamp(sx0 + 1, in_w);
                let mut ar = 0.0f32;
                let mut ag = 0.0f32;
                let mut ab = 0.0f32;
                for sy in sy0..sy1 {
                    let r0 = (sy * in_w + sx0) * 3;
                    let r1 = (sy * in_w + sx1) * 3;
                    for px in src[r0..r1].as_chunks::<3>().0 {
                        ar += px[0];
                        ag += px[1];
                        ab += px[2];
                    }
                }
                let inv = 1.0 / ((sy1 - sy0) * (sx1 - sx0)).max(1) as f32;
                let oi = (ly * grid_w + gx) * 3;
                chunk[oi] = ar * inv;
                chunk[oi + 1] = ag * inv;
                chunk[oi + 2] = ab * inv;
            }
        }
    });
}

/// Parallel O(1)-per-pixel sliding-window separable box blur (1-channel, zero alloc).
fn separable_box_blur_1ch(
    src: &[f32],
    tmp: &mut [f32],
    dst: &mut [f32],
    w: usize,
    h: usize,
    radius: usize,
) {
    let inv = 1.0 / (2 * radius + 1) as f32;
    let r = radius;

    // Horizontal sliding-window pass (parallel by rows).
    pool::parallel_rows_mut(tmp, w, 16, |y0, out_chunk| {
        let rows = out_chunk.len() / w;
        for ly in 0..rows {
            let srow = &src[(y0 + ly) * w..(y0 + ly + 1) * w];
            let drow = &mut out_chunk[ly * w..(ly + 1) * w];
            let mut sum = srow[0] * (r + 1) as f32;
            for k in 1..=r {
                sum += srow[k.min(w - 1)];
            }
            for (x, slot) in drow.iter_mut().enumerate().take(w) {
                *slot = sum * inv;
                let rem_x = x.saturating_sub(r);
                let add_x = (x + r + 1).min(w - 1);
                sum += srow[add_x] - srow[rem_x];
            }
        }
    });

    // Vertical sliding-window pass (parallel by column strips for cache locality).
    let workers = pool::worker_count();
    let cols_per_chunk = (w / workers.max(1)).max(32);
    let dst_len = dst.len();
    // Use `parallel_for` over column bands: actually each row in `dst` is interleaved across cols,
    // so run row-major vertical box accumulation in horizontal strips using column accumulators!
    pool::parallel_rows_mut(dst, w, 16, |y0, out_chunk| {
        let rows = out_chunk.len() / w;
        let mut acc = vec![0.0f32; cols_per_chunk.min(w)];
        for cx0 in (0..w).step_by(cols_per_chunk) {
            let cx1 = (cx0 + cols_per_chunk).min(w);
            let cw = cx1 - cx0;
            let buf = &mut acc[..cw];
            // Seed window around row y0.
            buf.fill(0.0);
            for k in -(r as isize)..=(r as isize) {
                let yy = (y0 as isize + k).clamp(0, h as isize - 1) as usize;
                let trow = &tmp[yy * w + cx0..yy * w + cx1];
                for i in 0..cw {
                    buf[i] += trow[i];
                }
            }
            for ly in 0..rows {
                let drow = &mut out_chunk[ly * w + cx0..ly * w + cx1];
                for i in 0..cw {
                    drow[i] = buf[i] * inv;
                }
                if ly + 1 < rows {
                    let y = y0 + ly;
                    let rem_y = y.saturating_sub(r);
                    let add_y = (y + r + 1).min(h - 1);
                    let r_row = &tmp[rem_y * w + cx0..rem_y * w + cx1];
                    let a_row = &tmp[add_y * w + cx0..add_y * w + cx1];
                    for i in 0..cw {
                        buf[i] += a_row[i] - r_row[i];
                    }
                }
            }
        }
    });
    let _ = dst_len;
}

/// Parallel O(1)-per-pixel sliding-window separable box blur (3-channel RGB, zero per-pass heap alloc).
fn separable_box_blur_3ch(
    src: &[f32],
    tmp: &mut [f32],
    dst: &mut [f32],
    w: usize,
    h: usize,
    radius: usize,
) {
    let inv = 1.0 / (2 * radius + 1) as f32;
    let r = radius;
    let stride = w * 3;

    // Horizontal sliding-window pass (parallel by rows).
    pool::parallel_rows_mut(tmp, stride, 16, |y0, out_chunk| {
        let rows = out_chunk.len() / stride;
        for ly in 0..rows {
            let srow = &src[(y0 + ly) * stride..(y0 + ly + 1) * stride];
            let drow = &mut out_chunk[ly * stride..(ly + 1) * stride];
            let mut sr = srow[0] * (r + 1) as f32;
            let mut sg = srow[1] * (r + 1) as f32;
            let mut sb = srow[2] * (r + 1) as f32;
            for k in 1..=r {
                let ki = k.min(w - 1) * 3;
                sr += srow[ki];
                sg += srow[ki + 1];
                sb += srow[ki + 2];
            }
            for x in 0..w {
                let di = x * 3;
                drow[di] = sr * inv;
                drow[di + 1] = sg * inv;
                drow[di + 2] = sb * inv;
                let ri = x.saturating_sub(r) * 3;
                let ai = (x + r + 1).min(w - 1) * 3;
                sr += srow[ai] - srow[ri];
                sg += srow[ai + 1] - srow[ri + 1];
                sb += srow[ai + 2] - srow[ri + 2];
            }
        }
    });

    // Vertical sliding-window pass (parallel row strips + cache-local sub-strips).
    let strip_elems = (64 * 3).min(stride);
    pool::parallel_rows_mut(dst, stride, 16, |y0, out_chunk| {
        let rows = out_chunk.len() / stride;
        let mut acc = vec![0.0f32; strip_elems];
        for c0 in (0..stride).step_by(strip_elems) {
            let c1 = (c0 + strip_elems).min(stride);
            let cw = c1 - c0;
            let buf = &mut acc[..cw];
            buf.fill(0.0);
            for k in -(r as isize)..=(r as isize) {
                let yy = (y0 as isize + k).clamp(0, h as isize - 1) as usize;
                let trow = &tmp[yy * stride + c0..yy * stride + c1];
                for i in 0..cw {
                    buf[i] += trow[i];
                }
            }
            for ly in 0..rows {
                let drow = &mut out_chunk[ly * stride + c0..ly * stride + c1];
                for i in 0..cw {
                    drow[i] = buf[i] * inv;
                }
                if ly + 1 < rows {
                    let y = y0 + ly;
                    let rem_y = y.saturating_sub(r);
                    let add_y = (y + r + 1).min(h - 1);
                    let r_row = &tmp[rem_y * stride + c0..rem_y * stride + c1];
                    let a_row = &tmp[add_y * stride + c0..add_y * stride + c1];
                    for i in 0..cw {
                        buf[i] += a_row[i] - r_row[i];
                    }
                }
            }
        }
    });
}

fn unsharp_3x3_1ch(src: &[f32], dst: &mut [f32], w: usize, h: usize, amount: f32) {
    pool::parallel_rows_mut(dst, w, 16, |y0, out_chunk| {
        let rows = out_chunk.len() / w;
        for ly in 0..rows {
            let y = y0 + ly;
            let ym = y.saturating_sub(1) * w;
            let yc = y * w;
            let yp = (y + 1).min(h - 1) * w;
            let drow = &mut out_chunk[ly * w..(ly + 1) * w];
            for (x, slot) in drow.iter_mut().enumerate() {
                let xm = x.saturating_sub(1);
                let xp = (x + 1).min(w - 1);
                let center = src[yc + x];
                let blur = (src[ym + xm]
                    + src[ym + x] * 2.0
                    + src[ym + xp]
                    + src[yc + xm] * 2.0
                    + center * 4.0
                    + src[yc + xp] * 2.0
                    + src[yp + xm]
                    + src[yp + x] * 2.0
                    + src[yp + xp])
                    * (1.0 / 16.0);
                *slot = (center + (center - blur) * amount).clamp(0.0, 1.0);
            }
        }
    });
}

fn unsharp_3x3_3ch(src: &[f32], dst: &mut [f32], w: usize, h: usize, amount: f32) {
    let stride = w * 3;
    pool::parallel_rows_mut(dst, stride, 16, |y0, out_chunk| {
        let rows = out_chunk.len() / stride;
        for ly in 0..rows {
            let y = y0 + ly;
            let ym = y.saturating_sub(1) * stride;
            let yc = y * stride;
            let yp = (y + 1).min(h - 1) * stride;
            let drow = &mut out_chunk[ly * stride..(ly + 1) * stride];
            for x in 0..w {
                let xm = x.saturating_sub(1) * 3;
                let xc = x * 3;
                let xp = (x + 1).min(w - 1) * 3;
                for c in 0..3 {
                    let center = src[yc + xc + c];
                    let blur = (src[ym + xm + c]
                        + src[ym + xc + c] * 2.0
                        + src[ym + xp + c]
                        + src[yc + xm + c] * 2.0
                        + center * 4.0
                        + src[yc + xp + c] * 2.0
                        + src[yp + xm + c]
                        + src[yp + xc + c] * 2.0
                        + src[yp + xp + c])
                        * (1.0 / 16.0);
                    drow[xc + c] = (center + (center - blur) * amount).clamp(0.0, 1.0);
                }
            }
        }
    });
}

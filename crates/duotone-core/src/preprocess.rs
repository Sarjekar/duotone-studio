use crate::color::{
    Rgb, compute_luma, linear_to_srgb, normalize_channel_mix, srgb_to_linear, srgb_to_linear_lut,
};
use crate::config::{AlphaMode, DitherConfig, PhotoAdjustments};

/// Reusable scratch buffers to avoid per-frame heap churn during live playback.
#[derive(Clone, Debug, Default)]
pub struct DitherScratch {
    /// Intermediate flattened RGB buffer at full input resolution (optional blur).
    pub blur_src: Vec<f32>,
    pub blur_tmp: Vec<f32>,
    /// Downsampled float RGB buffer at `(grid_w * grid_h * 3)`.
    pub grid_rgb: Vec<f32>,
    /// Downsampled float alpha buffer at `(grid_w * grid_h)`.
    pub grid_alpha: Vec<f32>,
    /// Downsampled luminance buffer at `(grid_w * grid_h)`.
    pub grid_luma: Vec<f32>,
    /// Secondary buffer for 3×3 unsharp sharpen.
    pub sharp_tmp: Vec<f32>,
    /// Error diffusion scratch (`f32`).
    pub err_a: Vec<f32>,
    pub err_b: Vec<f32>,
    pub err_c: Vec<f32>,
    /// Quantized macro grid RGB output (`grid_w * grid_h * 3`).
    pub out_grid_rgb: Vec<u8>,
    /// Quantized macro grid palette indices (`grid_w * grid_h`), used for 1/2/4-bit PLTE PNG & GIF.
    pub out_grid_idx: Vec<u8>,
    /// Cached Hilbert curve order for `(last_hilbert_w, last_hilbert_h)`.
    pub hilbert_cache: Vec<(usize, usize)>,
    pub last_hilbert_dim: (usize, usize),
}

impl DitherScratch {
    pub fn new() -> Self {
        Self::default()
    }
}

/// Applies the full tone curve to a normalized value `v` in `[0.0, 1.0]`.
#[inline]
pub fn apply_tone_curve(mut v: f32, photo: &PhotoAdjustments) -> f32 {
    // 1. Exposure (EV stops).
    if photo.exposure.abs() > 1e-4 {
        v *= 2.0f32.powf(photo.exposure);
    }
    v = v.clamp(0.0, 1.0);

    // 2. Shadows / Highlights (smooth tonal masks).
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

    // 3. Brightness.
    if photo.brightness.abs() > 1e-4 {
        v += photo.brightness / 200.0;
    }
    v = v.clamp(0.0, 1.0);

    // 4. Contrast around 0.5 midpoint.
    if photo.contrast.abs() > 1e-4 {
        let c = (photo.contrast / 100.0).clamp(-1.0, 1.0);
        let factor = (1.0 + c) / (1.0 - c * 0.92).max(0.08);
        v = (v - 0.5) * factor + 0.5;
    }
    v = v.clamp(0.0, 1.0);

    // 5. Gamma.
    if (photo.gamma - 1.0).abs() > 1e-4 {
        let g = photo.gamma.clamp(0.10, 5.0);
        v = v.powf(1.0 / g);
    }

    // 6. Threshold bias.
    if photo.bias.abs() > 1e-4 {
        v += photo.bias / 200.0;
    }
    v = v.clamp(0.0, 1.0);

    // 7. Invert.
    if photo.invert {
        v = 1.0 - v;
    }

    // 8. Black point / white point stretch & flat lock.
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

/// Computes `grid_rgb`, `grid_alpha`, and `grid_luma` inside `scratch`.
pub fn prepare_grid(
    src_rgba: &[u8],
    in_w: usize,
    in_h: usize,
    grid_w: usize,
    grid_h: usize,
    cfg: &DitherConfig,
    scratch: &mut DitherScratch,
) {
    let paper = cfg.color_mode.paper_color();
    let paper_r = paper.r as f32 / 255.0;
    let paper_g = paper.g as f32 / 255.0;
    let paper_b = paper.b as f32 / 255.0;
    let linear_lut = srgb_to_linear_lut();
    let photo = &cfg.photo;
    let use_linear = photo.linear_light;
    let gcount = grid_w * grid_h;

    scratch.grid_rgb.resize(gcount * 3, 0.0);
    scratch.grid_alpha.resize(gcount, 1.0);
    scratch.grid_luma.resize(gcount, 0.0);

    let blur_active = photo.blur > 0.5 && in_w >= 3 && in_h >= 3;

    if blur_active {
        // Flatten full source into float RGB (in working space) and run separable box blur.
        let total = in_w * in_h * 3;
        scratch.blur_src.resize(total, 0.0);
        scratch.blur_tmp.resize(total, 0.0);

        for i in 0..(in_w * in_h) {
            let p = i * 4;
            let a = src_rgba[p + 3] as f32 / 255.0;
            let sr = if use_linear {
                linear_lut[src_rgba[p] as usize]
            } else {
                src_rgba[p] as f32 / 255.0
            };
            let sg = if use_linear {
                linear_lut[src_rgba[p + 1] as usize]
            } else {
                src_rgba[p + 1] as f32 / 255.0
            };
            let sb = if use_linear {
                linear_lut[src_rgba[p + 2] as usize]
            } else {
                src_rgba[p + 2] as f32 / 255.0
            };
            let pr = if use_linear {
                linear_lut[paper.r as usize]
            } else {
                paper_r
            };
            let pg = if use_linear {
                linear_lut[paper.g as usize]
            } else {
                paper_g
            };
            let pb = if use_linear {
                linear_lut[paper.b as usize]
            } else {
                paper_b
            };

            let (r, g, b) = if matches!(cfg.alpha_mode, AlphaMode::FlattenToPaper) && a < 1.0 {
                (
                    sr * a + pr * (1.0 - a),
                    sg * a + pg * (1.0 - a),
                    sb * a + pb * (1.0 - a),
                )
            } else {
                (sr, sg, sb)
            };
            scratch.blur_src[i * 3] = r;
            scratch.blur_src[i * 3 + 1] = g;
            scratch.blur_src[i * 3 + 2] = b;
        }

        let radius = ((photo.blur / 100.0) * 6.0).round().max(1.0) as usize;
        // Two passes of separable box blur approximate a smooth Gaussian cleanly.
        for _ in 0..2 {
            separable_box_blur(&scratch.blur_src, &mut scratch.blur_tmp, in_w, in_h, radius);
            std::mem::swap(&mut scratch.blur_src, &mut scratch.blur_tmp);
        }

        area_downsample_rgb_f32(
            &scratch.blur_src,
            src_rgba,
            in_w,
            in_h,
            &mut scratch.grid_rgb,
            &mut scratch.grid_alpha,
            grid_w,
            grid_h,
        );
    } else {
        area_downsample_rgba_u8(
            src_rgba,
            in_w,
            in_h,
            &mut scratch.grid_rgb,
            &mut scratch.grid_alpha,
            grid_w,
            grid_h,
            Rgb::new(paper.r, paper.g, paper.b),
            cfg.alpha_mode,
            use_linear,
        );
    }

    // Detail Sharpen (3×3 unsharp mask on macro grid).
    if photo.sharpen > 0.5 && grid_w >= 3 && grid_h >= 3 {
        let amt = (photo.sharpen / 100.0) * 1.6;
        scratch.sharp_tmp.resize(gcount * 3, 0.0);
        unsharp_3x3(
            &scratch.grid_rgb,
            &mut scratch.sharp_tmp,
            grid_w,
            grid_h,
            amt,
        );
        std::mem::swap(&mut scratch.grid_rgb, &mut scratch.sharp_tmp);
    }

    // Compute luminance (Rec. 709 or normalized RGB channel mixer) and apply tone curve.
    let weights = if photo.use_channel_mix {
        normalize_channel_mix(photo.channel_mix)
    } else {
        [0.2126, 0.7152, 0.0722]
    };

    for i in 0..gcount {
        let mut r = scratch.grid_rgb[i * 3].clamp(0.0, 1.0);
        let mut g = scratch.grid_rgb[i * 3 + 1].clamp(0.0, 1.0);
        let mut b = scratch.grid_rgb[i * 3 + 2].clamp(0.0, 1.0);

        let mut luma = compute_luma(r, g, b, weights);
        luma = apply_tone_curve(luma, photo);
        // If linear light was active for luminance averaging, convert back to perceptual
        // sRGB domain before threshold comparisons so 50% gray matches visual midpoint.
        if use_linear {
            luma = linear_to_srgb(luma);
        }
        scratch.grid_luma[i] = luma;

        // Also update per-channel RGB for RGB Per-Channel mode.
        r = apply_tone_curve(r, photo);
        g = apply_tone_curve(g, photo);
        b = apply_tone_curve(b, photo);
        if use_linear {
            r = linear_to_srgb(r);
            g = linear_to_srgb(g);
            b = linear_to_srgb(b);
        }

        if let crate::config::ColorMode::RgbChannels { saturation, .. } = cfg.color_mode
            && (saturation - 100.0).abs() > 0.25
        {
            let sat = saturation.clamp(0.0, 200.0) / 100.0;
            let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            r = (y + (r - y) * sat).clamp(0.0, 1.0);
            g = (y + (g - y) * sat).clamp(0.0, 1.0);
            b = (y + (b - y) * sat).clamp(0.0, 1.0);
        }

        scratch.grid_rgb[i * 3] = r;
        scratch.grid_rgb[i * 3 + 1] = g;
        scratch.grid_rgb[i * 3 + 2] = b;
    }

    // Keep unused import check satisfied if compiled without linear helper.
    let _ = srgb_to_linear;
}

fn area_downsample_rgba_u8(
    src: &[u8],
    in_w: usize,
    in_h: usize,
    dst_rgb: &mut [f32],
    dst_alpha: &mut [f32],
    grid_w: usize,
    grid_h: usize,
    paper: Rgb,
    alpha_mode: AlphaMode,
    use_linear: bool,
) {
    let lut = srgb_to_linear_lut();
    let pr = if use_linear {
        lut[paper.r as usize]
    } else {
        paper.r as f32 / 255.0
    };
    let pg = if use_linear {
        lut[paper.g as usize]
    } else {
        paper.g as f32 / 255.0
    };
    let pb = if use_linear {
        lut[paper.b as usize]
    } else {
        paper.b as f32 / 255.0
    };

    let flatten = matches!(alpha_mode, AlphaMode::FlattenToPaper);
    let sx_scale = in_w as f64 / grid_w as f64;
    let sy_scale = in_h as f64 / grid_h as f64;

    // Fast path: exact 1:1 copy.
    if grid_w == in_w && grid_h == in_h {
        let count = in_w * in_h;
        for i in 0..count {
            let p = i * 4;
            let a = src[p + 3] as f32 / 255.0;
            let mut r = if use_linear {
                lut[src[p] as usize]
            } else {
                src[p] as f32 / 255.0
            };
            let mut g = if use_linear {
                lut[src[p + 1] as usize]
            } else {
                src[p + 1] as f32 / 255.0
            };
            let mut b = if use_linear {
                lut[src[p + 2] as usize]
            } else {
                src[p + 2] as f32 / 255.0
            };
            if flatten && a < 1.0 {
                r = r * a + pr * (1.0 - a);
                g = g * a + pg * (1.0 - a);
                b = b * a + pb * (1.0 - a);
            }
            dst_rgb[i * 3] = r;
            dst_rgb[i * 3 + 1] = g;
            dst_rgb[i * 3 + 2] = b;
            dst_alpha[i] = a;
        }
        return;
    }

    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .min(16);

    if grid_w * grid_h < 65_536 || threads <= 1 {
        downsample_rows_u8(
            0, grid_h, src, in_w, in_h, dst_rgb, dst_alpha, grid_w, sx_scale, sy_scale, pr, pg, pb,
            flatten, use_linear, lut,
        );
    } else {
        let rows_per_chunk = grid_h.div_ceil(threads);
        std::thread::scope(|scope| {
            let mut rgb_rest = dst_rgb;
            let mut alpha_rest = dst_alpha;
            for t in 0..threads {
                let y0 = t * rows_per_chunk;
                if y0 >= grid_h {
                    break;
                }
                let y1 = (y0 + rows_per_chunk).min(grid_h);
                let chunk_rows = y1 - y0;
                let (rgb_chunk, next_rgb) = rgb_rest.split_at_mut(chunk_rows * grid_w * 3);
                let (alpha_chunk, next_alpha) = alpha_rest.split_at_mut(chunk_rows * grid_w);
                rgb_rest = next_rgb;
                alpha_rest = next_alpha;
                scope.spawn(move || {
                    downsample_rows_u8(
                        y0,
                        y1,
                        src,
                        in_w,
                        in_h,
                        rgb_chunk,
                        alpha_chunk,
                        grid_w,
                        sx_scale,
                        sy_scale,
                        pr,
                        pg,
                        pb,
                        flatten,
                        use_linear,
                        lut,
                    );
                });
            }
        });
    }
}

fn downsample_rows_u8(
    y0: usize,
    y1: usize,
    src: &[u8],
    in_w: usize,
    in_h: usize,
    dst_rgb: &mut [f32],
    dst_alpha: &mut [f32],
    grid_w: usize,
    sx_scale: f64,
    sy_scale: f64,
    pr: f32,
    pg: f32,
    pb: f32,
    flatten: bool,
    use_linear: bool,
    lut: &[f32; 256],
) {
    for gy in y0..y1 {
        let sy0 = (gy as f64 * sy_scale).floor() as usize;
        let sy1 = (((gy + 1) as f64 * sy_scale).ceil() as usize).clamp(sy0 + 1, in_h);
        let local_y = gy - y0;

        for gx in 0..grid_w {
            let sx0 = (gx as f64 * sx_scale).floor() as usize;
            let sx1 = (((gx + 1) as f64 * sx_scale).ceil() as usize).clamp(sx0 + 1, in_w);

            let mut acc_r = 0.0f32;
            let mut acc_g = 0.0f32;
            let mut acc_b = 0.0f32;
            let mut acc_a = 0.0f32;
            let mut count = 0u32;

            for sy in sy0..sy1 {
                let row = sy * in_w;
                for sx in sx0..sx1 {
                    let p = (row + sx) * 4;
                    let a = src[p + 3] as f32 / 255.0;
                    let mut r = if use_linear {
                        lut[src[p] as usize]
                    } else {
                        src[p] as f32 / 255.0
                    };
                    let mut g = if use_linear {
                        lut[src[p + 1] as usize]
                    } else {
                        src[p + 1] as f32 / 255.0
                    };
                    let mut b = if use_linear {
                        lut[src[p + 2] as usize]
                    } else {
                        src[p + 2] as f32 / 255.0
                    };
                    if flatten && a < 1.0 {
                        r = r * a + pr * (1.0 - a);
                        g = g * a + pg * (1.0 - a);
                        b = b * a + pb * (1.0 - a);
                    }
                    acc_r += r;
                    acc_g += g;
                    acc_b += b;
                    acc_a += a;
                    count += 1;
                }
            }

            let inv = 1.0 / count.max(1) as f32;
            let oi = local_y * grid_w + gx;
            dst_rgb[oi * 3] = acc_r * inv;
            dst_rgb[oi * 3 + 1] = acc_g * inv;
            dst_rgb[oi * 3 + 2] = acc_b * inv;
            dst_alpha[oi] = acc_a * inv;
        }
    }
}

fn area_downsample_rgb_f32(
    src_rgb: &[f32],
    src_rgba: &[u8],
    in_w: usize,
    in_h: usize,
    dst_rgb: &mut [f32],
    dst_alpha: &mut [f32],
    grid_w: usize,
    grid_h: usize,
) {
    let sx_scale = in_w as f64 / grid_w as f64;
    let sy_scale = in_h as f64 / grid_h as f64;

    for gy in 0..grid_h {
        let sy0 = (gy as f64 * sy_scale).floor() as usize;
        let sy1 = (((gy + 1) as f64 * sy_scale).ceil() as usize).clamp(sy0 + 1, in_h);
        for gx in 0..grid_w {
            let sx0 = (gx as f64 * sx_scale).floor() as usize;
            let sx1 = (((gx + 1) as f64 * sx_scale).ceil() as usize).clamp(sx0 + 1, in_w);
            let mut ar = 0.0f32;
            let mut ag = 0.0f32;
            let mut ab = 0.0f32;
            let mut aa = 0.0f32;
            let mut cnt = 0u32;
            for sy in sy0..sy1 {
                let row = sy * in_w;
                for sx in sx0..sx1 {
                    let i = row + sx;
                    ar += src_rgb[i * 3];
                    ag += src_rgb[i * 3 + 1];
                    ab += src_rgb[i * 3 + 2];
                    aa += src_rgba[i * 4 + 3] as f32 / 255.0;
                    cnt += 1;
                }
            }
            let inv = 1.0 / cnt.max(1) as f32;
            let oi = gy * grid_w + gx;
            dst_rgb[oi * 3] = ar * inv;
            dst_rgb[oi * 3 + 1] = ag * inv;
            dst_rgb[oi * 3 + 2] = ab * inv;
            dst_alpha[oi] = aa * inv;
        }
    }
}

fn separable_box_blur(src: &[f32], dst: &mut [f32], w: usize, h: usize, radius: usize) {
    let mut horiz = vec![0.0f32; w * h * 3];
    let r = radius as isize;
    let inv = 1.0 / (2 * radius + 1) as f32;

    // Horizontal pass.
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let mut sr = 0.0f32;
            let mut sg = 0.0f32;
            let mut sb = 0.0f32;
            for k in -r..=r {
                let xx = (x as isize + k).clamp(0, w as isize - 1) as usize;
                let idx = (row + xx) * 3;
                sr += src[idx];
                sg += src[idx + 1];
                sb += src[idx + 2];
            }
            let oi = (row + x) * 3;
            horiz[oi] = sr * inv;
            horiz[oi + 1] = sg * inv;
            horiz[oi + 2] = sb * inv;
        }
    }

    // Vertical pass.
    for y in 0..h {
        for x in 0..w {
            let mut sr = 0.0f32;
            let mut sg = 0.0f32;
            let mut sb = 0.0f32;
            for k in -r..=r {
                let yy = (y as isize + k).clamp(0, h as isize - 1) as usize;
                let idx = (yy * w + x) * 3;
                sr += horiz[idx];
                sg += horiz[idx + 1];
                sb += horiz[idx + 2];
            }
            let oi = (y * w + x) * 3;
            dst[oi] = sr * inv;
            dst[oi + 1] = sg * inv;
            dst[oi + 2] = sb * inv;
        }
    }
}

fn unsharp_3x3(src: &[f32], dst: &mut [f32], w: usize, h: usize, amount: f32) {
    for y in 0..h {
        let ym = y.saturating_sub(1);
        let yp = (y + 1).min(h - 1);
        for x in 0..w {
            let xm = x.saturating_sub(1);
            let xp = (x + 1).min(w - 1);
            let ci = (y * w + x) * 3;

            for c in 0..3 {
                let center = src[ci + c];
                let blur = (src[(ym * w + xm) * 3 + c]
                    + src[(ym * w + x) * 3 + c] * 2.0
                    + src[(ym * w + xp) * 3 + c]
                    + src[(y * w + xm) * 3 + c] * 2.0
                    + center * 4.0
                    + src[(y * w + xp) * 3 + c] * 2.0
                    + src[(yp * w + xm) * 3 + c]
                    + src[(yp * w + x) * 3 + c] * 2.0
                    + src[(yp * w + xp) * 3 + c])
                    * (1.0 / 16.0);
                dst[ci + c] = (center + (center - blur) * amount).clamp(0.0, 1.0);
            }
        }
    }
}

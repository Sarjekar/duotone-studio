use crate::color::Rgb;
use crate::config::{Algorithm, AlphaMode, ColorMode, DitherConfig};
use crate::matrices::{
    BLUE_NOISE_DIM, bayer_matrix, blue_noise_64, halftone_matrix, hilbert_order,
    interleaved_gradient_noise, riemersma_weights, white_noise,
};
pub use crate::preprocess::DitherScratch;
use crate::preprocess::prepare_grid;
use crate::raster::rasterize_grid;

/// Error diffusion tap `(dx, dy, weight)`.
#[derive(Clone, Copy, Debug)]
pub struct DiffTap {
    pub dx: isize,
    pub dy: isize,
    pub weight: f32,
}

/// Returns `(divisor, taps)` for an error-diffusion algorithm.
pub const fn error_kernel(algo: Algorithm) -> Option<(f32, &'static [DiffTap])> {
    const FS: &[DiffTap] = &[
        DiffTap {
            dx: 1,
            dy: 0,
            weight: 7.0,
        },
        DiffTap {
            dx: -1,
            dy: 1,
            weight: 3.0,
        },
        DiffTap {
            dx: 0,
            dy: 1,
            weight: 5.0,
        },
        DiffTap {
            dx: 1,
            dy: 1,
            weight: 1.0,
        },
    ];
    const FFS: &[DiffTap] = &[
        DiffTap {
            dx: 1,
            dy: 0,
            weight: 3.0,
        },
        DiffTap {
            dx: 0,
            dy: 1,
            weight: 3.0,
        },
        DiffTap {
            dx: 1,
            dy: 1,
            weight: 2.0,
        },
    ];
    const ATK: &[DiffTap] = &[
        DiffTap {
            dx: 1,
            dy: 0,
            weight: 1.0,
        },
        DiffTap {
            dx: 2,
            dy: 0,
            weight: 1.0,
        },
        DiffTap {
            dx: -1,
            dy: 1,
            weight: 1.0,
        },
        DiffTap {
            dx: 0,
            dy: 1,
            weight: 1.0,
        },
        DiffTap {
            dx: 1,
            dy: 1,
            weight: 1.0,
        },
        DiffTap {
            dx: 0,
            dy: 2,
            weight: 1.0,
        },
    ];
    const JJN: &[DiffTap] = &[
        DiffTap {
            dx: 1,
            dy: 0,
            weight: 7.0,
        },
        DiffTap {
            dx: 2,
            dy: 0,
            weight: 5.0,
        },
        DiffTap {
            dx: -2,
            dy: 1,
            weight: 3.0,
        },
        DiffTap {
            dx: -1,
            dy: 1,
            weight: 5.0,
        },
        DiffTap {
            dx: 0,
            dy: 1,
            weight: 7.0,
        },
        DiffTap {
            dx: 1,
            dy: 1,
            weight: 5.0,
        },
        DiffTap {
            dx: 2,
            dy: 1,
            weight: 3.0,
        },
        DiffTap {
            dx: -2,
            dy: 2,
            weight: 1.0,
        },
        DiffTap {
            dx: -1,
            dy: 2,
            weight: 3.0,
        },
        DiffTap {
            dx: 0,
            dy: 2,
            weight: 5.0,
        },
        DiffTap {
            dx: 1,
            dy: 2,
            weight: 3.0,
        },
        DiffTap {
            dx: 2,
            dy: 2,
            weight: 1.0,
        },
    ];
    const STUCKI: &[DiffTap] = &[
        DiffTap {
            dx: 1,
            dy: 0,
            weight: 8.0,
        },
        DiffTap {
            dx: 2,
            dy: 0,
            weight: 4.0,
        },
        DiffTap {
            dx: -2,
            dy: 1,
            weight: 2.0,
        },
        DiffTap {
            dx: -1,
            dy: 1,
            weight: 4.0,
        },
        DiffTap {
            dx: 0,
            dy: 1,
            weight: 8.0,
        },
        DiffTap {
            dx: 1,
            dy: 1,
            weight: 4.0,
        },
        DiffTap {
            dx: 2,
            dy: 1,
            weight: 2.0,
        },
        DiffTap {
            dx: -2,
            dy: 2,
            weight: 1.0,
        },
        DiffTap {
            dx: -1,
            dy: 2,
            weight: 2.0,
        },
        DiffTap {
            dx: 0,
            dy: 2,
            weight: 4.0,
        },
        DiffTap {
            dx: 1,
            dy: 2,
            weight: 2.0,
        },
        DiffTap {
            dx: 2,
            dy: 2,
            weight: 1.0,
        },
    ];
    const BURKES: &[DiffTap] = &[
        DiffTap {
            dx: 1,
            dy: 0,
            weight: 8.0,
        },
        DiffTap {
            dx: 2,
            dy: 0,
            weight: 4.0,
        },
        DiffTap {
            dx: -2,
            dy: 1,
            weight: 2.0,
        },
        DiffTap {
            dx: -1,
            dy: 1,
            weight: 4.0,
        },
        DiffTap {
            dx: 0,
            dy: 1,
            weight: 8.0,
        },
        DiffTap {
            dx: 1,
            dy: 1,
            weight: 4.0,
        },
        DiffTap {
            dx: 2,
            dy: 1,
            weight: 2.0,
        },
    ];
    const SIERRA3: &[DiffTap] = &[
        DiffTap {
            dx: 1,
            dy: 0,
            weight: 5.0,
        },
        DiffTap {
            dx: 2,
            dy: 0,
            weight: 3.0,
        },
        DiffTap {
            dx: -2,
            dy: 1,
            weight: 2.0,
        },
        DiffTap {
            dx: -1,
            dy: 1,
            weight: 4.0,
        },
        DiffTap {
            dx: 0,
            dy: 1,
            weight: 5.0,
        },
        DiffTap {
            dx: 1,
            dy: 1,
            weight: 4.0,
        },
        DiffTap {
            dx: 2,
            dy: 1,
            weight: 2.0,
        },
        DiffTap {
            dx: -1,
            dy: 2,
            weight: 2.0,
        },
        DiffTap {
            dx: 0,
            dy: 2,
            weight: 3.0,
        },
        DiffTap {
            dx: 1,
            dy: 2,
            weight: 2.0,
        },
    ];
    const SIERRA2: &[DiffTap] = &[
        DiffTap {
            dx: 1,
            dy: 0,
            weight: 4.0,
        },
        DiffTap {
            dx: 2,
            dy: 0,
            weight: 3.0,
        },
        DiffTap {
            dx: -2,
            dy: 1,
            weight: 1.0,
        },
        DiffTap {
            dx: -1,
            dy: 1,
            weight: 2.0,
        },
        DiffTap {
            dx: 0,
            dy: 1,
            weight: 3.0,
        },
        DiffTap {
            dx: 1,
            dy: 1,
            weight: 2.0,
        },
        DiffTap {
            dx: 2,
            dy: 1,
            weight: 1.0,
        },
    ];
    const SIERRA_LITE: &[DiffTap] = &[
        DiffTap {
            dx: 1,
            dy: 0,
            weight: 2.0,
        },
        DiffTap {
            dx: -1,
            dy: 1,
            weight: 1.0,
        },
        DiffTap {
            dx: 0,
            dy: 1,
            weight: 1.0,
        },
    ];
    const SHIAU_FAN: &[DiffTap] = &[
        DiffTap {
            dx: 1,
            dy: 0,
            weight: 8.0,
        },
        DiffTap {
            dx: -3,
            dy: 1,
            weight: 1.0,
        },
        DiffTap {
            dx: -2,
            dy: 1,
            weight: 1.0,
        },
        DiffTap {
            dx: -1,
            dy: 1,
            weight: 2.0,
        },
        DiffTap {
            dx: 0,
            dy: 1,
            weight: 4.0,
        },
    ];
    const STEVENSON_ARCE: &[DiffTap] = &[
        DiffTap {
            dx: 2,
            dy: 0,
            weight: 32.0,
        },
        DiffTap {
            dx: -3,
            dy: 1,
            weight: 12.0,
        },
        DiffTap {
            dx: -1,
            dy: 1,
            weight: 26.0,
        },
        DiffTap {
            dx: 1,
            dy: 1,
            weight: 30.0,
        },
        DiffTap {
            dx: 3,
            dy: 1,
            weight: 16.0,
        },
        DiffTap {
            dx: -2,
            dy: 2,
            weight: 12.0,
        },
        DiffTap {
            dx: 0,
            dy: 2,
            weight: 26.0,
        },
        DiffTap {
            dx: 2,
            dy: 2,
            weight: 12.0,
        },
        DiffTap {
            dx: -3,
            dy: 3,
            weight: 5.0,
        },
        DiffTap {
            dx: -1,
            dy: 3,
            weight: 12.0,
        },
        DiffTap {
            dx: 1,
            dy: 3,
            weight: 12.0,
        },
        DiffTap {
            dx: 3,
            dy: 3,
            weight: 5.0,
        },
    ];

    match algo {
        Algorithm::FloydSteinberg => Some((16.0, FS)),
        Algorithm::FalseFloydSteinberg => Some((8.0, FFS)),
        Algorithm::Atkinson => Some((8.0, ATK)),
        Algorithm::JarvisJudiceNinke => Some((48.0, JJN)),
        Algorithm::Stucki => Some((42.0, STUCKI)),
        Algorithm::Burkes => Some((32.0, BURKES)),
        Algorithm::Sierra3 => Some((32.0, SIERRA3)),
        Algorithm::Sierra2 => Some((16.0, SIERRA2)),
        Algorithm::SierraLite => Some((4.0, SIERRA_LITE)),
        Algorithm::ShiauFan => Some((16.0, SHIAU_FAN)),
        Algorithm::StevensonArce => Some((200.0, STEVENSON_ARCE)),
        _ => None,
    }
}

/// Output produced by the dithering engine.
#[derive(Clone, Debug)]
pub struct DitherOutput {
    pub width: u32,
    pub height: u32,
    /// Packed RGBA8 pixels (`width * height * 4`).
    pub rgba: Vec<u8>,
    /// Optional indexed palette for 1-Bit Duotone (2 colors) or Multi-Tone (`2..=16` colors).
    pub palette: Option<Vec<Rgb>>,
    /// Packed palette indices (`width * height`) when `palette.is_some()` and alpha is flattened.
    pub indices: Option<Vec<u8>>,
    pub has_alpha: bool,
}

/// Dithers an RGBA8 image into a full `DitherOutput` (with indexed palette metadata when applicable).
pub fn dither_image(
    src_rgba: &[u8],
    in_w: u32,
    in_h: u32,
    cfg: &DitherConfig,
    frame_index: u64,
    scratch: &mut DitherScratch,
) -> DitherOutput {
    let cfg = cfg.sanitized();
    let (out_w, out_h) = cfg.output_sizing.resolve(in_w, in_h);
    let mut rgba = vec![0u8; (out_w as usize) * (out_h as usize) * 4];
    let (palette, indices) = dither_rgba_frame(
        src_rgba,
        in_w,
        in_h,
        &cfg,
        frame_index,
        scratch,
        &mut rgba,
        out_w,
        out_h,
    );
    let has_alpha = matches!(cfg.alpha_mode, AlphaMode::PreserveAlpha);
    DitherOutput {
        width: out_w,
        height: out_h,
        rgba,
        palette,
        indices,
        has_alpha,
    }
}

/// Dithers an RGBA8 frame directly into caller-owned `out_rgba` (`out_w * out_h * 4`).
/// Returns `(palette, indices)` when indexed PNG/GIF encoding is possible.
pub fn dither_rgba_frame(
    src_rgba: &[u8],
    in_w: u32,
    in_h: u32,
    cfg: &DitherConfig,
    frame_index: u64,
    scratch: &mut DitherScratch,
    out_rgba: &mut [u8],
    out_w: u32,
    out_h: u32,
) -> (Option<Vec<Rgb>>, Option<Vec<u8>>) {
    let (gw_u, gh_u) = cfg.grid_mode.resolve(in_w, in_h);
    let gw = gw_u as usize;
    let gh = gh_u as usize;
    let gcount = gw * gh;

    prepare_grid(src_rgba, in_w as usize, in_h as usize, gw, gh, cfg, scratch);

    scratch.out_grid_rgb.resize(gcount * 3, 0);
    scratch.out_grid_idx.resize(gcount, 0);

    let effective_seed = if cfg.animate_noise {
        cfg.seed.wrapping_add(frame_index.wrapping_mul(0x9E37_79B9))
    } else {
        cfg.seed
    };

    let strength = (cfg.strength / 100.0).clamp(0.0, 2.0);

    let palette: Option<Vec<Rgb>> = match &cfg.color_mode {
        ColorMode::Duotone { ink, paper } => {
            let pal = vec![*ink, *paper];
            dither_scalar_to_palette(gw, gh, &pal, cfg, effective_seed, strength, scratch);
            Some(pal)
        }
        ColorMode::Palette { colors } => {
            let pal = sort_palette_by_luma(colors);
            dither_scalar_to_palette(gw, gh, &pal, cfg, effective_seed, strength, scratch);
            Some(pal)
        }
        ColorMode::RgbChannels { levels, .. } => {
            dither_rgb_channels(gw, gh, *levels, cfg, effective_seed, strength, scratch);
            None
        }
    };

    let preserve_alpha = matches!(cfg.alpha_mode, AlphaMode::PreserveAlpha);
    let paper = cfg.color_mode.paper_color();

    let out_indices = if let Some(ref pal) = palette {
        if !preserve_alpha {
            let mut idx_buf = vec![0u8; (out_w as usize) * (out_h as usize)];
            crate::raster::rasterize_indexed(
                &scratch.out_grid_idx,
                pal,
                gw,
                gh,
                &mut idx_buf,
                out_rgba,
                out_w as usize,
                out_h as usize,
                cfg.pixel_shape,
                cfg.pixel_gap,
                paper,
            );
            Some(idx_buf)
        } else {
            rasterize_grid(
                &scratch.out_grid_rgb,
                &scratch.grid_alpha,
                gw,
                gh,
                out_rgba,
                out_w as usize,
                out_h as usize,
                cfg.pixel_shape,
                cfg.pixel_gap,
                paper,
                true,
            );
            None
        }
    } else {
        rasterize_grid(
            &scratch.out_grid_rgb,
            &scratch.grid_alpha,
            gw,
            gh,
            out_rgba,
            out_w as usize,
            out_h as usize,
            cfg.pixel_shape,
            cfg.pixel_gap,
            paper,
            preserve_alpha,
        );
        None
    };

    (palette, out_indices)
}

/// Ensures palette stops are cleanly ordered from darkest to brightest.
fn sort_palette_by_luma(colors: &[Rgb]) -> Vec<Rgb> {
    let mut pal = colors.to_vec();
    // Preserve exact user order if already 2 colors (allows inverted Ink/Paper pairs!).
    if pal.len() <= 2 {
        return pal;
    }
    pal.sort_by(|a, b| {
        a.luma_srgb()
            .partial_cmp(&b.luma_srgb())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    pal
}

#[inline]
fn threshold_for(algo: Algorithm, x: usize, y: usize, cfg: &DitherConfig, seed: u64) -> f32 {
    match algo {
        Algorithm::Bayer => {
            let dim = cfg.bayer_size.dim();
            let mat = bayer_matrix(dim);
            mat[(y % dim) * dim + (x % dim)]
        }
        Algorithm::HalftoneClustered => {
            let dim = cfg.halftone_size.dim();
            let mat = halftone_matrix(dim);
            mat[(y % dim) * dim + (x % dim)]
        }
        Algorithm::BlueNoise => {
            let mat = blue_noise_64();
            mat[(y % BLUE_NOISE_DIM) * BLUE_NOISE_DIM + (x % BLUE_NOISE_DIM)]
        }
        Algorithm::Ign => interleaved_gradient_noise(x as u32, y as u32),
        Algorithm::WhiteNoise => white_noise(x as u32, y as u32, seed),
        Algorithm::Threshold => 0.5,
        _ => 0.5,
    }
}

/// Quantizes scalar luminance `v` into palette index `0..pal.len()` using threshold `t` in `[0,1]`.
#[inline]
fn quantize_scalar_ordered(v: f32, levels: usize, t: f32, strength: f32) -> usize {
    if levels <= 1 {
        return 0;
    }
    let max_idx = (levels - 1) as f32;
    if v <= 0.0 {
        return 0;
    }
    if v >= 1.0 {
        return levels - 1;
    }
    let scaled = v * max_idx;
    let base = scaled.floor();
    let frac = scaled - base;
    let adj_t = (0.5 + (t - 0.5) * strength).clamp(0.0, 1.0);
    // Use `0.5 + (t - 0.5)` so strength=0 gives clean 0.5 rounding posterization.
    let idx = if frac >= adj_t {
        base as usize + 1
    } else {
        base as usize
    };
    idx.min(levels - 1)
}

/// Direct nearest-level quantization for error diffusion / Riemersma.
#[inline]
fn quantize_scalar_nearest(v: f32, levels: usize) -> (usize, f32) {
    let max_idx = (levels - 1) as f32;
    let q = (v.clamp(0.0, 1.0) * max_idx).round();
    let idx = (q as usize).min(levels - 1);
    (idx, q / max_idx)
}

fn dither_scalar_to_palette(
    gw: usize,
    gh: usize,
    pal: &[Rgb],
    cfg: &DitherConfig,
    seed: u64,
    strength: f32,
    scratch: &mut DitherScratch,
) {
    let n_levels = pal.len().max(2);
    let gcount = gw * gh;

    if let Some((div, taps)) = error_kernel(cfg.algorithm) {
        scratch.err_a.resize(gcount, 0.0);
        scratch.err_a.copy_from_slice(&scratch.grid_luma[..gcount]);
        let factor = strength / div;
        let serpentine = cfg.serpentine;

        for y in 0..gh {
            let reverse = serpentine && (y % 2 == 1);
            let row = y * gw;
            for step in 0..gw {
                let x = if reverse { gw - 1 - step } else { step };
                let idx = row + x;
                let old = scratch.err_a[idx];
                let (pi, new_val) = quantize_scalar_nearest(old, n_levels);
                scratch.out_grid_idx[idx] = pi as u8;
                let c = pal[pi];
                scratch.out_grid_rgb[idx * 3] = c.r;
                scratch.out_grid_rgb[idx * 3 + 1] = c.g;
                scratch.out_grid_rgb[idx * 3 + 2] = c.b;

                let err = old - new_val;
                if err != 0.0 && factor > 0.0 {
                    let dir = if reverse { -1isize } else { 1isize };
                    for tap in taps {
                        let nx = x as isize + tap.dx * dir;
                        let ny = y as isize + tap.dy;
                        if nx >= 0 && nx < gw as isize && ny >= 0 && ny < gh as isize {
                            let ni = (ny as usize) * gw + (nx as usize);
                            scratch.err_a[ni] =
                                (scratch.err_a[ni] + err * tap.weight * factor).clamp(-0.25, 1.25);
                        }
                    }
                }
            }
        }
        return;
    }

    if cfg.algorithm == Algorithm::Riemersma {
        if scratch.last_hilbert_dim != (gw, gh) {
            scratch.hilbert_cache = hilbert_order(gw, gh);
            scratch.last_hilbert_dim = (gw, gh);
        }
        let weights = riemersma_weights();
        let mut history = [0.0f32; 16];
        let mut head = 0usize;

        for &(x, y) in &scratch.hilbert_cache {
            let idx = y * gw + x;
            let mut acc_err = 0.0f32;
            for (k, &w) in weights.iter().enumerate() {
                acc_err += history[(head + k) & 15] * w;
            }
            let val = (scratch.grid_luma[idx] + acc_err * strength).clamp(-0.25, 1.25);
            let (pi, new_val) = quantize_scalar_nearest(val, n_levels);
            scratch.out_grid_idx[idx] = pi as u8;
            let c = pal[pi];
            scratch.out_grid_rgb[idx * 3] = c.r;
            scratch.out_grid_rgb[idx * 3 + 1] = c.g;
            scratch.out_grid_rgb[idx * 3 + 2] = c.b;

            history[head] = val - new_val;
            head = (head + 1) & 15;
        }
        return;
    }

    // Group 1: Ordered / Point-wise (parallelized cleanly with std::thread::scope).
    let algo = cfg.algorithm;
    let luma = &scratch.grid_luma[..gcount];
    let out_idx = &mut scratch.out_grid_idx[..gcount];
    let out_rgb = &mut scratch.out_grid_rgb[..gcount * 3];

    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .min(16);

    if gcount < 65_536 || threads <= 1 {
        ordered_scalar_rows(
            0, gh, gw, luma, out_idx, out_rgb, pal, algo, cfg, seed, strength,
        );
    } else {
        let rows_per_chunk = gh.div_ceil(threads);
        std::thread::scope(|scope| {
            let mut idx_rest = out_idx;
            let mut rgb_rest = out_rgb;
            for t in 0..threads {
                let y0 = t * rows_per_chunk;
                if y0 >= gh {
                    break;
                }
                let y1 = (y0 + rows_per_chunk).min(gh);
                let nrows = y1 - y0;
                let (idx_chunk, next_idx) = idx_rest.split_at_mut(nrows * gw);
                let (rgb_chunk, next_rgb) = rgb_rest.split_at_mut(nrows * gw * 3);
                idx_rest = next_idx;
                rgb_rest = next_rgb;
                let luma_slice = &luma[y0 * gw..y1 * gw];
                scope.spawn(move || {
                    ordered_scalar_rows(
                        y0, y1, gw, luma_slice, idx_chunk, rgb_chunk, pal, algo, cfg, seed,
                        strength,
                    );
                });
            }
        });
    }
}

fn ordered_scalar_rows(
    y0: usize,
    y1: usize,
    gw: usize,
    luma: &[f32],
    out_idx: &mut [u8],
    out_rgb: &mut [u8],
    pal: &[Rgb],
    algo: Algorithm,
    cfg: &DitherConfig,
    seed: u64,
    strength: f32,
) {
    let n_levels = pal.len().max(2);
    for gy in y0..y1 {
        let ly = gy - y0;
        let row = ly * gw;
        for gx in 0..gw {
            let v = luma[row + gx];
            let t = threshold_for(algo, gx, gy, cfg, seed);
            let pi = quantize_scalar_ordered(v, n_levels, t, strength);
            out_idx[row + gx] = pi as u8;
            let c = pal[pi];
            let oi = (row + gx) * 3;
            out_rgb[oi] = c.r;
            out_rgb[oi + 1] = c.g;
            out_rgb[oi + 2] = c.b;
        }
    }
}

fn dither_rgb_channels(
    gw: usize,
    gh: usize,
    levels: u8,
    cfg: &DitherConfig,
    seed: u64,
    strength: f32,
    scratch: &mut DitherScratch,
) {
    let n_levels = (levels.clamp(2, 16)) as usize;
    let gcount = gw * gh;
    let max_idx = (n_levels - 1) as f32;

    if let Some((div, taps)) = error_kernel(cfg.algorithm) {
        scratch.err_a.resize(gcount, 0.0);
        scratch.err_b.resize(gcount, 0.0);
        scratch.err_c.resize(gcount, 0.0);
        for i in 0..gcount {
            scratch.err_a[i] = scratch.grid_rgb[i * 3];
            scratch.err_b[i] = scratch.grid_rgb[i * 3 + 1];
            scratch.err_c[i] = scratch.grid_rgb[i * 3 + 2];
        }
        let factor = strength / div;
        let serpentine = cfg.serpentine;

        for ch in 0..3 {
            let buf = match ch {
                0 => &mut scratch.err_a[..gcount],
                1 => &mut scratch.err_b[..gcount],
                _ => &mut scratch.err_c[..gcount],
            };
            for y in 0..gh {
                let reverse = serpentine && (y % 2 == 1);
                let row = y * gw;
                for step in 0..gw {
                    let x = if reverse { gw - 1 - step } else { step };
                    let idx = row + x;
                    let old = buf[idx];
                    let (_, new_val) = quantize_scalar_nearest(old, n_levels);
                    scratch.out_grid_rgb[idx * 3 + ch] = (new_val * 255.0).round() as u8;
                    let err = old - new_val;
                    if err != 0.0 && factor > 0.0 {
                        let dir = if reverse { -1isize } else { 1isize };
                        for tap in taps {
                            let nx = x as isize + tap.dx * dir;
                            let ny = y as isize + tap.dy;
                            if nx >= 0 && nx < gw as isize && ny >= 0 && ny < gh as isize {
                                let ni = (ny as usize) * gw + (nx as usize);
                                buf[ni] = (buf[ni] + err * tap.weight * factor).clamp(-0.25, 1.25);
                            }
                        }
                    }
                }
            }
        }
        return;
    }

    if cfg.algorithm == Algorithm::Riemersma {
        if scratch.last_hilbert_dim != (gw, gh) {
            scratch.hilbert_cache = hilbert_order(gw, gh);
            scratch.last_hilbert_dim = (gw, gh);
        }
        let weights = riemersma_weights();
        let mut hist = [[0.0f32; 16]; 3];
        let mut head = 0usize;

        for &(x, y) in &scratch.hilbert_cache {
            let idx = y * gw + x;
            for (ch, ch_hist) in hist.iter_mut().enumerate() {
                let mut acc = 0.0f32;
                for (k, &w) in weights.iter().enumerate() {
                    acc += ch_hist[(head + k) & 15] * w;
                }
                let val = (scratch.grid_rgb[idx * 3 + ch] + acc * strength).clamp(-0.25, 1.25);
                let (_, new_val) = quantize_scalar_nearest(val, n_levels);
                scratch.out_grid_rgb[idx * 3 + ch] = (new_val * 255.0).round() as u8;
                ch_hist[head] = val - new_val;
            }
            head = (head + 1) & 15;
        }
        return;
    }

    // Group 1: Ordered / Point-wise per channel.
    let algo = cfg.algorithm;
    for gy in 0..gh {
        let row = gy * gw;
        for gx in 0..gw {
            let i = row + gx;
            let t = threshold_for(algo, gx, gy, cfg, seed);
            for ch in 0..3 {
                let v = scratch.grid_rgb[i * 3 + ch];
                let qi = quantize_scalar_ordered(v, n_levels, t, strength);
                scratch.out_grid_rgb[i * 3 + ch] = ((qi as f32 / max_idx) * 255.0).round() as u8;
            }
        }
    }
}

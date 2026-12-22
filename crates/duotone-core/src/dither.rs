//! High-performance 18-algorithm pure-Rust dithering engine.
//!
//! Features:
//! - Fused single-pass parallel fast paths for 1:1 ordered dithering (Duotone, Multi-Tone, RGB).
//! - Persistent worker-pool parallel strips with hoisted pre-scaled threshold tiles.
//! - Compact 4-row padded rolling ring buffers for error diffusion + unrolled Floyd–Steinberg.
//! - Exact Black/White Point flat-cut locking across ALL 18 algorithms (zero stray dots).
//! - Parallel 3-channel RGB error diffusion.
//! - Cached compact `Vec<u32>` Hilbert indices for Riemersma.
//! - Zero-allocation `dither_rgba_frame_preview` for live GUI & streaming video.

use crate::color::Rgb;
use crate::config::{Algorithm, AlphaMode, ColorMode, DitherConfig, PixelShape};
use crate::matrices::{
    BLUE_NOISE_DIM, bayer_matrix, blue_noise_64, halftone_matrix, hilbert_indices,
    interleaved_gradient_noise, riemersma_weights, white_noise,
};
use crate::pool;
pub use crate::preprocess::DitherScratch;
use crate::preprocess::{ChannelLuts, TONE_LUT_LEN, ToneLut, prepare_grid_ex};
use crate::raster::{rasterize_grid, rasterize_indexed_opt};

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
    let (palette, indices) = dither_rgba_frame_internal(
        src_rgba,
        in_w,
        in_h,
        &cfg,
        frame_index,
        scratch,
        &mut rgba,
        out_w,
        out_h,
        true,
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
#[allow(clippy::too_many_arguments)]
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
    dither_rgba_frame_internal(
        src_rgba,
        in_w,
        in_h,
        cfg,
        frame_index,
        scratch,
        out_rgba,
        out_w,
        out_h,
        true,
    )
}

/// Zero-allocation fast path for live GUI preview and streaming video encoders that
/// only need `out_rgba` and never encode indexed PNG/GIF indices.
#[allow(clippy::too_many_arguments)]
pub fn dither_rgba_frame_preview(
    src_rgba: &[u8],
    in_w: u32,
    in_h: u32,
    cfg: &DitherConfig,
    frame_index: u64,
    scratch: &mut DitherScratch,
    out_rgba: &mut [u8],
    out_w: u32,
    out_h: u32,
) {
    let _ = dither_rgba_frame_internal(
        src_rgba,
        in_w,
        in_h,
        cfg,
        frame_index,
        scratch,
        out_rgba,
        out_w,
        out_h,
        false,
    );
}

#[derive(Clone, Copy)]
enum OrderedTile {
    Matrix {
        dim: usize,
        mask: usize,
        f: &'static [f32],
    },
    Ign,
    WhiteNoise(u64),
    Threshold,
}

impl OrderedTile {
    fn for_algo(algo: Algorithm, cfg: &DitherConfig, seed: u64) -> Option<Self> {
        match algo {
            Algorithm::Bayer => {
                let dim = cfg.bayer_size.dim();
                Some(Self::Matrix {
                    dim,
                    mask: dim - 1,
                    f: bayer_matrix(dim),
                })
            }
            Algorithm::HalftoneClustered => {
                let dim = cfg.halftone_size.dim();
                Some(Self::Matrix {
                    dim,
                    mask: dim - 1,
                    f: halftone_matrix(dim),
                })
            }
            Algorithm::BlueNoise => Some(Self::Matrix {
                dim: BLUE_NOISE_DIM,
                mask: BLUE_NOISE_DIM - 1,
                f: blue_noise_64(),
            }),
            Algorithm::Ign => Some(Self::Ign),
            Algorithm::WhiteNoise => Some(Self::WhiteNoise(seed)),
            Algorithm::Threshold => Some(Self::Threshold),
            _ => None,
        }
    }
}

/// Builds a pre-scaled threshold vector (`0.5 + (t - 0.5) * strength`) clamped to `[0, 1]`.
fn build_prescaled_tile_f32(mat: &[f32], strength: f32) -> Vec<f32> {
    mat.iter()
        .map(|&t| (0.5 + (t - 0.5) * strength).clamp(0.0, 1.0))
        .collect()
}

/// Builds a pre-scaled `u16` threshold vector (`1..=65535`) so `v == 0` stays `0` and `v == 65535` stays `1`.
fn build_prescaled_tile_u16(mat: &[f32], strength: f32) -> Vec<u16> {
    mat.iter()
        .map(|&t| {
            let adj = (0.5 + (t - 0.5) * strength).clamp(0.0, 1.0);
            (adj * 65535.0 + 0.5).floor().clamp(1.0, 65535.0) as u16
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn dither_rgba_frame_internal(
    src_rgba: &[u8],
    in_w: u32,
    in_h: u32,
    cfg: &DitherConfig,
    frame_index: u64,
    scratch: &mut DitherScratch,
    out_rgba: &mut [u8],
    out_w: u32,
    out_h: u32,
    want_indices: bool,
) -> (Option<Vec<Rgb>>, Option<Vec<u8>>) {
    let (gw_u, gh_u) = cfg.grid_mode.resolve(in_w, in_h);
    let gw = gw_u as usize;
    let gh = gh_u as usize;
    let gcount = gw * gh;
    let iw = in_w as usize;
    let ih = in_h as usize;
    let ow = out_w as usize;
    let oh = out_h as usize;

    let effective_seed = if cfg.animate_noise {
        cfg.seed.wrapping_add(frame_index.wrapping_mul(0x9E37_79B9))
    } else {
        cfg.seed
    };
    let strength = (cfg.strength / 100.0).clamp(0.0, 2.0);
    let preserve_alpha = matches!(cfg.alpha_mode, AlphaMode::PreserveAlpha);
    let paper = cfg.color_mode.paper_color();
    let blur_active = cfg.photo.blur > 0.5 && iw >= 3 && ih >= 3;
    let sharpen_active = cfg.photo.sharpen > 0.5 && gw >= 3 && gh >= 3;
    let plain_square = cfg.pixel_shape == PixelShape::Square && cfg.pixel_gap < 0.1;

    // =========================================================================
    // FUSED SINGLE-PASS FAST PATHS (scale == 1, Square, gap == 0, no blur/sharpen)
    // Reads RGBA directly -> LUT -> threshold -> writes packed u32 RGBA in parallel!
    // =========================================================================
    if gw == iw
        && gh == ih
        && ow == iw
        && oh == ih
        && plain_square
        && !blur_active
        && !sharpen_active
        && !preserve_alpha
        && let Some(tile) = OrderedTile::for_algo(cfg.algorithm, cfg, effective_seed)
    {
        match &cfg.color_mode {
            ColorMode::Duotone { ink, paper: pap } => {
                let pal = vec![*ink, *pap];
                let ch_luts = ChannelLuts::build(cfg);
                let tone = scratch.get_tone_lut(&cfg.photo);
                let mut idx_buf = if want_indices {
                    Some(vec![0u8; ow * oh])
                } else {
                    None
                };
                fused_duotone_ordered(
                    src_rgba,
                    out_rgba,
                    idx_buf.as_deref_mut(),
                    iw,
                    ih,
                    *ink,
                    *pap,
                    &ch_luts,
                    tone,
                    tile,
                    strength,
                );
                return (Some(pal), idx_buf);
            }
            ColorMode::Palette { colors } => {
                // BUG-CORE-01 fix: preserve exact user-ordered palette stops!
                let pal = colors.clone();
                if pal.len() >= 2 {
                    let ch_luts = ChannelLuts::build(cfg);
                    let tone = scratch.get_tone_lut(&cfg.photo);
                    let mut idx_buf = if want_indices {
                        Some(vec![0u8; ow * oh])
                    } else {
                        None
                    };
                    fused_palette_ordered(
                        src_rgba,
                        out_rgba,
                        idx_buf.as_deref_mut(),
                        iw,
                        ih,
                        &pal,
                        &ch_luts,
                        tone,
                        tile,
                        strength,
                    );
                    return (Some(pal), idx_buf);
                }
            }
            ColorMode::RgbChannels { levels, saturation } => {
                let tone = scratch.get_tone_lut(&cfg.photo);
                fused_rgb_ordered(
                    src_rgba,
                    out_rgba,
                    iw,
                    ih,
                    *levels,
                    *saturation,
                    cfg.photo.linear_light,
                    paper,
                    tone,
                    tile,
                    strength,
                );
                return (None, None);
            }
        }
    }

    // =========================================================================
    // GENERAL PATH (scale > 1, blur/sharpen, shapes/gap, error diffusion, Riemersma)
    // =========================================================================
    let is_rgb_mode = matches!(cfg.color_mode, ColorMode::RgbChannels { .. });
    let need_rgb_out = is_rgb_mode || preserve_alpha;
    prepare_grid_ex(
        src_rgba,
        iw,
        ih,
        gw,
        gh,
        cfg,
        is_rgb_mode,
        preserve_alpha,
        scratch,
    );

    if !is_rgb_mode {
        scratch.out_grid_idx.resize(gcount, 0);
    }
    if need_rgb_out {
        scratch.out_grid_rgb.resize(gcount * 3, 0);
    }

    let lock_black = cfg.photo.black_point > 0.0;
    let lock_white = cfg.photo.white_point < 100.0;

    let palette: Option<Vec<Rgb>> = match &cfg.color_mode {
        ColorMode::Duotone { ink, paper: pap } => {
            let pal = vec![*ink, *pap];
            dither_scalar_to_palette(
                gw,
                gh,
                &pal,
                cfg,
                effective_seed,
                strength,
                lock_black,
                lock_white,
                need_rgb_out,
                scratch,
            );
            Some(pal)
        }
        ColorMode::Palette { colors } => {
            // BUG-CORE-01 fix: respect user stop order (so ReversePalette & custom order work).
            let pal = colors.clone();
            dither_scalar_to_palette(
                gw,
                gh,
                &pal,
                cfg,
                effective_seed,
                strength,
                lock_black,
                lock_white,
                need_rgb_out,
                scratch,
            );
            Some(pal)
        }
        ColorMode::RgbChannels { levels, .. } => {
            dither_rgb_channels(
                gw,
                gh,
                *levels,
                cfg,
                effective_seed,
                strength,
                lock_black,
                lock_white,
                scratch,
            );
            None
        }
    };

    let out_indices = if let Some(ref pal) = palette {
        if !preserve_alpha {
            if want_indices {
                let mut idx_buf = vec![0u8; ow * oh];
                rasterize_indexed_opt(
                    &scratch.out_grid_idx[..gcount],
                    pal,
                    gw,
                    gh,
                    Some(&mut idx_buf),
                    out_rgba,
                    ow,
                    oh,
                    cfg.pixel_shape,
                    cfg.pixel_gap,
                    paper,
                );
                Some(idx_buf)
            } else {
                rasterize_indexed_opt(
                    &scratch.out_grid_idx[..gcount],
                    pal,
                    gw,
                    gh,
                    None,
                    out_rgba,
                    ow,
                    oh,
                    cfg.pixel_shape,
                    cfg.pixel_gap,
                    paper,
                );
                None
            }
        } else {
            rasterize_grid(
                &scratch.out_grid_rgb[..gcount * 3],
                &scratch.grid_alpha[..gcount],
                gw,
                gh,
                out_rgba,
                ow,
                oh,
                cfg.pixel_shape,
                cfg.pixel_gap,
                paper,
                true,
            );
            None
        }
    } else {
        let alpha_slice = if preserve_alpha {
            &scratch.grid_alpha[..gcount]
        } else {
            &[]
        };
        rasterize_grid(
            &scratch.out_grid_rgb[..gcount * 3],
            alpha_slice,
            gw,
            gh,
            out_rgba,
            ow,
            oh,
            cfg.pixel_shape,
            cfg.pixel_gap,
            paper,
            preserve_alpha,
        );
        None
    };

    (palette, out_indices)
}

#[inline]
fn pack_rgba_u32(c: Rgb) -> u32 {
    u32::from_ne_bytes([c.r, c.g, c.b, 255])
}

#[allow(clippy::too_many_arguments)]
fn fused_duotone_ordered(
    src_rgba: &[u8],
    out_rgba: &mut [u8],
    out_idx: Option<&mut [u8]>,
    w: usize,
    _h: usize,
    ink: Rgb,
    paper: Rgb,
    ch_luts: &ChannelLuts,
    tone: &ToneLut,
    tile: OrderedTile,
    strength: f32,
) {
    let ink_b = pack_rgba_u32(ink).to_ne_bytes();
    let pap_b = pack_rgba_u32(paper).to_ne_bytes();
    let paper_l = ch_luts.paper_luma;
    let tone_u16 = &tone.u16_vals;
    let row_bytes = w * 4;

    let prescaled_u16 = match tile {
        OrderedTile::Matrix { f, .. } => build_prescaled_tile_u16(f, strength),
        _ => Vec::new(),
    };

    let run_rows = |y0: usize, dst_chunk: &mut [u8], mut idx_chunk: Option<&mut [u8]>| {
        let rows = dst_chunk.len() / row_bytes;
        for ly in 0..rows {
            let y = y0 + ly;
            let s_row = &src_rgba[y * row_bytes..(y + 1) * row_bytes];
            let d_row = &mut dst_chunk[ly * row_bytes..(ly + 1) * row_bytes];
            let s_px = s_row.as_chunks::<4>().0;
            let d_px = d_row.as_chunks_mut::<4>().0;
            let i_row_opt = idx_chunk
                .as_deref_mut()
                .map(|ic| &mut ic[ly * w..(ly + 1) * w]);

            match tile {
                OrderedTile::Matrix { dim, mask, .. } => {
                    let t_row = &prescaled_u16[(y & mask) * dim..(y & mask) * dim + dim];
                    if let Some(i_row) = i_row_opt {
                        for x in 0..w {
                            let v = eval_luma_u16(s_px[x], ch_luts, tone_u16, paper_l);
                            let bit = if v >= t_row[x & mask] { 1u8 } else { 0u8 };
                            i_row[x] = bit;
                            d_px[x] = if bit != 0 { pap_b } else { ink_b };
                        }
                    } else if dim == 8 {
                        let [t0, t1, t2, t3, t4, t5, t6, t7] = [
                            t_row[0], t_row[1], t_row[2], t_row[3], t_row[4], t_row[5], t_row[6],
                            t_row[7],
                        ];
                        let full_chunks = w / 8;
                        let mut x = 0usize;
                        for _ in 0..full_chunks {
                            d_px[x] = if eval_luma_u16(s_px[x], ch_luts, tone_u16, paper_l) >= t0 {
                                pap_b
                            } else {
                                ink_b
                            };
                            d_px[x + 1] =
                                if eval_luma_u16(s_px[x + 1], ch_luts, tone_u16, paper_l) >= t1 {
                                    pap_b
                                } else {
                                    ink_b
                                };
                            d_px[x + 2] =
                                if eval_luma_u16(s_px[x + 2], ch_luts, tone_u16, paper_l) >= t2 {
                                    pap_b
                                } else {
                                    ink_b
                                };
                            d_px[x + 3] =
                                if eval_luma_u16(s_px[x + 3], ch_luts, tone_u16, paper_l) >= t3 {
                                    pap_b
                                } else {
                                    ink_b
                                };
                            d_px[x + 4] =
                                if eval_luma_u16(s_px[x + 4], ch_luts, tone_u16, paper_l) >= t4 {
                                    pap_b
                                } else {
                                    ink_b
                                };
                            d_px[x + 5] =
                                if eval_luma_u16(s_px[x + 5], ch_luts, tone_u16, paper_l) >= t5 {
                                    pap_b
                                } else {
                                    ink_b
                                };
                            d_px[x + 6] =
                                if eval_luma_u16(s_px[x + 6], ch_luts, tone_u16, paper_l) >= t6 {
                                    pap_b
                                } else {
                                    ink_b
                                };
                            d_px[x + 7] =
                                if eval_luma_u16(s_px[x + 7], ch_luts, tone_u16, paper_l) >= t7 {
                                    pap_b
                                } else {
                                    ink_b
                                };
                            x += 8;
                        }
                        while x < w {
                            let v = eval_luma_u16(s_px[x], ch_luts, tone_u16, paper_l);
                            d_px[x] = if v >= t_row[x & 7] { pap_b } else { ink_b };
                            x += 1;
                        }
                    } else {
                        for x in 0..w {
                            let v = eval_luma_u16(s_px[x], ch_luts, tone_u16, paper_l);
                            d_px[x] = if v >= t_row[x & mask] { pap_b } else { ink_b };
                        }
                    }
                }
                OrderedTile::Ign => {
                    if let Some(i_row) = i_row_opt {
                        for x in 0..w {
                            let v = eval_luma_u16(s_px[x], ch_luts, tone_u16, paper_l);
                            let t = interleaved_gradient_noise(x as u32, y as u32);
                            let tu = ((0.5 + (t - 0.5) * strength).clamp(0.0, 1.0) * 65535.0 + 0.5)
                                .floor()
                                .clamp(1.0, 65535.0) as u16;
                            let bit = if v >= tu { 1u8 } else { 0u8 };
                            i_row[x] = bit;
                            d_px[x] = if bit != 0 { pap_b } else { ink_b };
                        }
                    } else {
                        for x in 0..w {
                            let v = eval_luma_u16(s_px[x], ch_luts, tone_u16, paper_l);
                            let t = interleaved_gradient_noise(x as u32, y as u32);
                            let tu = ((0.5 + (t - 0.5) * strength).clamp(0.0, 1.0) * 65535.0 + 0.5)
                                .floor()
                                .clamp(1.0, 65535.0) as u16;
                            d_px[x] = if v >= tu { pap_b } else { ink_b };
                        }
                    }
                }
                OrderedTile::WhiteNoise(seed) => {
                    if let Some(i_row) = i_row_opt {
                        for x in 0..w {
                            let v = eval_luma_u16(s_px[x], ch_luts, tone_u16, paper_l);
                            let t = white_noise(x as u32, y as u32, seed);
                            let tu = ((0.5 + (t - 0.5) * strength).clamp(0.0, 1.0) * 65535.0 + 0.5)
                                .floor()
                                .clamp(1.0, 65535.0) as u16;
                            let bit = if v >= tu { 1u8 } else { 0u8 };
                            i_row[x] = bit;
                            d_px[x] = if bit != 0 { pap_b } else { ink_b };
                        }
                    } else {
                        for x in 0..w {
                            let v = eval_luma_u16(s_px[x], ch_luts, tone_u16, paper_l);
                            let t = white_noise(x as u32, y as u32, seed);
                            let tu = ((0.5 + (t - 0.5) * strength).clamp(0.0, 1.0) * 65535.0 + 0.5)
                                .floor()
                                .clamp(1.0, 65535.0) as u16;
                            d_px[x] = if v >= tu { pap_b } else { ink_b };
                        }
                    }
                }
                OrderedTile::Threshold => {
                    if let Some(i_row) = i_row_opt {
                        for x in 0..w {
                            let v = eval_luma_u16(s_px[x], ch_luts, tone_u16, paper_l);
                            let bit = if v >= 32768 { 1u8 } else { 0u8 };
                            i_row[x] = bit;
                            d_px[x] = if bit != 0 { pap_b } else { ink_b };
                        }
                    } else {
                        for x in 0..w {
                            let v = eval_luma_u16(s_px[x], ch_luts, tone_u16, paper_l);
                            d_px[x] = if v >= 32768 { pap_b } else { ink_b };
                        }
                    }
                }
            }
        }
    };

    if let Some(idx_buf) = out_idx {
        pool::parallel_rows_2mut(out_rgba, row_bytes, idx_buf, w, 16, |y0, dc, ic| {
            run_rows(y0, dc, Some(ic));
        });
    } else {
        pool::parallel_rows_mut(out_rgba, row_bytes, 16, |y0, dc| {
            run_rows(y0, dc, None);
        });
    }
}

#[inline(always)]
fn eval_luma_u16(
    px: [u8; 4],
    ch: &ChannelLuts,
    tone_u16: &[u16; TONE_LUT_LEN],
    paper_l: f32,
) -> u16 {
    let idx = if px[3] == 255 {
        ch.luma_lut_idx(px[0], px[1], px[2])
    } else {
        let a = px[3] as f32 * (1.0 / 255.0);
        let l = ch.luma_f32(px[0], px[1], px[2]) * a + paper_l * (1.0 - a);
        (((l * (TONE_LUT_LEN - 1) as f32) + 0.5) as usize).min(TONE_LUT_LEN - 1)
    };
    tone_u16[idx]
}

#[allow(clippy::too_many_arguments)]
fn fused_palette_ordered(
    src_rgba: &[u8],
    out_rgba: &mut [u8],
    out_idx: Option<&mut [u8]>,
    w: usize,
    _h: usize,
    pal: &[Rgb],
    ch_luts: &ChannelLuts,
    tone: &ToneLut,
    tile: OrderedTile,
    strength: f32,
) {
    let n_levels = pal.len().min(16);
    let max_idx = (n_levels - 1) as f32;
    let mut pal_b = [[0u8; 4]; 16];
    for (i, c) in pal.iter().take(16).enumerate() {
        pal_b[i] = [c.r, c.g, c.b, 255];
    }
    let paper_l = ch_luts.paper_luma;
    let tone_f = &tone.f;
    let row_bytes = w * 4;
    let prescaled = match tile {
        OrderedTile::Matrix { f, .. } => build_prescaled_tile_f32(f, strength),
        _ => Vec::new(),
    };

    let run_rows = |y0: usize, dst_chunk: &mut [u8], mut idx_chunk: Option<&mut [u8]>| {
        let rows = dst_chunk.len() / row_bytes;
        for ly in 0..rows {
            let y = y0 + ly;
            let s_px = src_rgba[y * row_bytes..(y + 1) * row_bytes]
                .as_chunks::<4>()
                .0;
            let d_px = dst_chunk[ly * row_bytes..(ly + 1) * row_bytes]
                .as_chunks_mut::<4>()
                .0;
            let t_row = match tile {
                OrderedTile::Matrix { dim, mask, .. } => {
                    &prescaled[(y & mask) * dim..(y & mask) * dim + dim]
                }
                _ => &[],
            };

            if let Some(i_row) = idx_chunk
                .as_deref_mut()
                .map(|ic| &mut ic[ly * w..(ly + 1) * w])
            {
                for x in 0..w {
                    let px = s_px[x];
                    let li = if px[3] == 255 {
                        ch_luts.luma_lut_idx(px[0], px[1], px[2])
                    } else {
                        let a = px[3] as f32 * (1.0 / 255.0);
                        let l = ch_luts.luma_f32(px[0], px[1], px[2]) * a + paper_l * (1.0 - a);
                        (((l * (TONE_LUT_LEN - 1) as f32) + 0.5) as usize).min(TONE_LUT_LEN - 1)
                    };
                    let v = tone_f[li];
                    let adj_t = match tile {
                        OrderedTile::Matrix { mask, .. } => t_row[x & mask],
                        OrderedTile::Ign => (0.5
                            + (interleaved_gradient_noise(x as u32, y as u32) - 0.5) * strength)
                            .clamp(0.0, 1.0),
                        OrderedTile::WhiteNoise(seed) => (0.5
                            + (white_noise(x as u32, y as u32, seed) - 0.5) * strength)
                            .clamp(0.0, 1.0),
                        OrderedTile::Threshold => 0.5,
                    };
                    let pi = quantize_scalar_ordered_prescaled(v, n_levels, max_idx, adj_t);
                    i_row[x] = pi as u8;
                    d_px[x] = pal_b[pi];
                }
            } else {
                for x in 0..w {
                    let px = s_px[x];
                    let li = if px[3] == 255 {
                        ch_luts.luma_lut_idx(px[0], px[1], px[2])
                    } else {
                        let a = px[3] as f32 * (1.0 / 255.0);
                        let l = ch_luts.luma_f32(px[0], px[1], px[2]) * a + paper_l * (1.0 - a);
                        (((l * (TONE_LUT_LEN - 1) as f32) + 0.5) as usize).min(TONE_LUT_LEN - 1)
                    };
                    let v = tone_f[li];
                    let adj_t = match tile {
                        OrderedTile::Matrix { mask, .. } => t_row[x & mask],
                        OrderedTile::Ign => (0.5
                            + (interleaved_gradient_noise(x as u32, y as u32) - 0.5) * strength)
                            .clamp(0.0, 1.0),
                        OrderedTile::WhiteNoise(seed) => (0.5
                            + (white_noise(x as u32, y as u32, seed) - 0.5) * strength)
                            .clamp(0.0, 1.0),
                        OrderedTile::Threshold => 0.5,
                    };
                    let pi = quantize_scalar_ordered_prescaled(v, n_levels, max_idx, adj_t);
                    d_px[x] = pal_b[pi];
                }
            }
        }
    };

    if let Some(idx_buf) = out_idx {
        pool::parallel_rows_2mut(out_rgba, row_bytes, idx_buf, w, 16, |y0, dc, ic| {
            run_rows(y0, dc, Some(ic));
        });
    } else {
        pool::parallel_rows_mut(out_rgba, row_bytes, 16, |y0, dc| {
            run_rows(y0, dc, None);
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn fused_rgb_ordered(
    src_rgba: &[u8],
    out_rgba: &mut [u8],
    w: usize,
    _h: usize,
    levels: u8,
    saturation: f32,
    use_linear: bool,
    paper: Rgb,
    tone: &ToneLut,
    tile: OrderedTile,
    strength: f32,
) {
    let n_levels = levels.clamp(2, 16) as usize;
    let max_idx = (n_levels - 1) as f32;
    let sat_opt = if (saturation - 100.0).abs() > 0.25 {
        Some(saturation.clamp(0.0, 200.0) / 100.0)
    } else {
        None
    };

    // Build direct 256-entry per-channel sRGB -> toned f32 LUT (zero powf!).
    let lin = crate::color::srgb_to_linear_lut();
    let mut ch_lut = [0.0f32; 256];
    for i in 0..256 {
        let v = if use_linear {
            lin[i]
        } else {
            i as f32 * (1.0 / 255.0)
        };
        ch_lut[i] = tone.eval_f32(v);
    }

    let mut level_u8 = [0u8; 16];
    for (i, slot) in level_u8.iter_mut().enumerate().take(n_levels) {
        *slot = ((i as f32 / max_idx) * 255.0).round() as u8;
    }

    let prescaled = match tile {
        OrderedTile::Matrix { f, .. } => build_prescaled_tile_f32(f, strength),
        _ => Vec::new(),
    };
    let row_bytes = w * 4;
    let pr = paper.r as f32 * (1.0 / 255.0);
    let pg = paper.g as f32 * (1.0 / 255.0);
    let pb = paper.b as f32 * (1.0 / 255.0);

    pool::parallel_rows_mut(out_rgba, row_bytes, 16, |y0, dst_chunk| {
        let rows = dst_chunk.len() / row_bytes;
        for ly in 0..rows {
            let y = y0 + ly;
            let s_px = src_rgba[y * row_bytes..(y + 1) * row_bytes]
                .as_chunks::<4>()
                .0;
            let d_px = dst_chunk[ly * row_bytes..(ly + 1) * row_bytes]
                .as_chunks_mut::<4>()
                .0;
            let t_row = match tile {
                OrderedTile::Matrix { dim, mask, .. } => {
                    &prescaled[(y & mask) * dim..(y & mask) * dim + dim]
                }
                _ => &[],
            };

            for x in 0..w {
                let px = s_px[x];
                let (mut r, mut g, mut b) = if px[3] == 255 {
                    (
                        ch_lut[px[0] as usize],
                        ch_lut[px[1] as usize],
                        ch_lut[px[2] as usize],
                    )
                } else {
                    let a = px[3] as f32 * (1.0 / 255.0);
                    let ia = 1.0 - a;
                    let rr = (px[0] as f32 * (1.0 / 255.0)) * a + pr * ia;
                    let gg = (px[1] as f32 * (1.0 / 255.0)) * a + pg * ia;
                    let bb = (px[2] as f32 * (1.0 / 255.0)) * a + pb * ia;
                    (tone.eval_f32(rr), tone.eval_f32(gg), tone.eval_f32(bb))
                };
                if let Some(sat) = sat_opt {
                    let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                    r = (lum + (r - lum) * sat).clamp(0.0, 1.0);
                    g = (lum + (g - lum) * sat).clamp(0.0, 1.0);
                    b = (lum + (b - lum) * sat).clamp(0.0, 1.0);
                }
                let adj_t = match tile {
                    OrderedTile::Matrix { mask, .. } => t_row[x & mask],
                    OrderedTile::Ign => (0.5
                        + (interleaved_gradient_noise(x as u32, y as u32) - 0.5) * strength)
                        .clamp(0.0, 1.0),
                    OrderedTile::WhiteNoise(seed) => (0.5
                        + (white_noise(x as u32, y as u32, seed) - 0.5) * strength)
                        .clamp(0.0, 1.0),
                    OrderedTile::Threshold => 0.5,
                };
                let qr = quantize_scalar_ordered_prescaled(r, n_levels, max_idx, adj_t);
                let qg = quantize_scalar_ordered_prescaled(g, n_levels, max_idx, adj_t);
                let qb = quantize_scalar_ordered_prescaled(b, n_levels, max_idx, adj_t);
                d_px[x] = [level_u8[qr], level_u8[qg], level_u8[qb], 255];
            }
        }
    });
}

/// Quantizes scalar luminance `v` into palette index `0..levels` using pre-scaled `adj_t` in `[0,1]`.
#[inline(always)]
fn quantize_scalar_ordered_prescaled(v: f32, levels: usize, max_idx: f32, adj_t: f32) -> usize {
    if v <= 0.0 {
        return 0;
    }
    if v >= 1.0 {
        return levels - 1;
    }
    let scaled = v * max_idx;
    let base = scaled.floor();
    let frac = scaled - base;
    let idx = if frac >= adj_t {
        base as usize + 1
    } else {
        base as usize
    };
    idx.min(levels - 1)
}

/// Direct nearest-level quantization for error diffusion / Riemersma.
#[inline(always)]
fn quantize_scalar_nearest(v: f32, levels: usize, max_idx: f32, inv_max: f32) -> (usize, f32) {
    let q = (v.clamp(0.0, 1.0) * max_idx).round();
    let idx = (q as usize).min(levels - 1);
    (idx, q * inv_max)
}

#[allow(clippy::too_many_arguments)]
fn dither_scalar_to_palette(
    gw: usize,
    gh: usize,
    pal: &[Rgb],
    cfg: &DitherConfig,
    seed: u64,
    strength: f32,
    lock_black: bool,
    lock_white: bool,
    write_rgb: bool,
    scratch: &mut DitherScratch,
) {
    let n_levels = pal.len().max(2);
    let max_idx_f = (n_levels - 1) as f32;
    let inv_max = 1.0 / max_idx_f;
    let gcount = gw * gh;

    if let Some((div, taps)) = error_kernel(cfg.algorithm) {
        let factor = strength / div;
        let serpentine = cfg.serpentine;
        // 4-row padded rolling ring buffer (PAD=4 on both sides -> ZERO horizontal bounds checks!).
        const PAD: usize = 4;
        let rstride = gw + PAD * 2;
        scratch.err_a.resize(rstride * 4, 0.0);
        scratch.err_a.fill(0.0);

        let luma = &scratch.grid_luma[..gcount];
        let out_idx = &mut scratch.out_grid_idx[..gcount];
        let ring = &mut scratch.err_a[..rstride * 4];

        if cfg.algorithm == Algorithm::FloydSteinberg {
            // Specialized unrolled Floyd–Steinberg fast path (zero inner tap loop!).
            let k7 = 7.0 * factor;
            let k3 = 3.0 * factor;
            let k5 = 5.0 * factor;
            let k1 = 1.0 * factor;

            for y in 0..gh {
                let r0 = (y & 3) * rstride;
                let r1 = ((y + 1) & 3) * rstride;
                let r2 = ((y + 2) & 3) * rstride;
                ring[r2..r2 + rstride].fill(0.0);

                let reverse = serpentine && (y & 1 == 1);
                let lrow = y * gw;

                if !reverse {
                    for x in 0..gw {
                        let base_v = luma[lrow + x];
                        let px = x + PAD;
                        let (pi, err) = if lock_black && base_v <= 0.0 {
                            (0usize, 0.0f32)
                        } else if lock_white && base_v >= 1.0 {
                            (n_levels - 1, 0.0f32)
                        } else {
                            let old = (base_v + ring[r0 + px]).clamp(-0.25, 1.25);
                            let (pi, nv) =
                                quantize_scalar_nearest(old, n_levels, max_idx_f, inv_max);
                            (pi, old - nv)
                        };
                        out_idx[lrow + x] = pi as u8;
                        if err != 0.0 && factor > 0.0 {
                            ring[r0 + px + 1] = (ring[r0 + px + 1] + err * k7).clamp(-1.0, 1.0);
                            ring[r1 + px - 1] = (ring[r1 + px - 1] + err * k3).clamp(-1.0, 1.0);
                            ring[r1 + px] = (ring[r1 + px] + err * k5).clamp(-1.0, 1.0);
                            ring[r1 + px + 1] = (ring[r1 + px + 1] + err * k1).clamp(-1.0, 1.0);
                        }
                    }
                } else {
                    for x in (0..gw).rev() {
                        let base_v = luma[lrow + x];
                        let px = x + PAD;
                        let (pi, err) = if lock_black && base_v <= 0.0 {
                            (0usize, 0.0f32)
                        } else if lock_white && base_v >= 1.0 {
                            (n_levels - 1, 0.0f32)
                        } else {
                            let old = (base_v + ring[r0 + px]).clamp(-0.25, 1.25);
                            let (pi, nv) =
                                quantize_scalar_nearest(old, n_levels, max_idx_f, inv_max);
                            (pi, old - nv)
                        };
                        out_idx[lrow + x] = pi as u8;
                        if err != 0.0 && factor > 0.0 {
                            ring[r0 + px - 1] = (ring[r0 + px - 1] + err * k7).clamp(-1.0, 1.0);
                            ring[r1 + px + 1] = (ring[r1 + px + 1] + err * k3).clamp(-1.0, 1.0);
                            ring[r1 + px] = (ring[r1 + px] + err * k5).clamp(-1.0, 1.0);
                            ring[r1 + px - 1] = (ring[r1 + px - 1] + err * k1).clamp(-1.0, 1.0);
                        }
                    }
                }
            }
        } else {
            // General rolling 4-row padded error diffusion with pre-multiplied tap weights.
            let mut k_taps = [(0isize, 0usize, 0.0f32); 16];
            let nt = taps.len().min(16);
            for (i, tap) in taps.iter().take(nt).enumerate() {
                k_taps[i] = (tap.dx, tap.dy as usize, tap.weight * factor);
            }

            for y in 0..gh {
                let r_clear = ((y + 3) & 3) * rstride;
                ring[r_clear..r_clear + rstride].fill(0.0);

                let reverse = serpentine && (y & 1 == 1);
                let dir: isize = if reverse { -1 } else { 1 };
                let lrow = y * gw;
                let r0 = (y & 3) * rstride;

                for step in 0..gw {
                    let x = if reverse { gw - 1 - step } else { step };
                    let base_v = luma[lrow + x];
                    let px = x + PAD;
                    let (pi, err) = if lock_black && base_v <= 0.0 {
                        (0usize, 0.0f32)
                    } else if lock_white && base_v >= 1.0 {
                        (n_levels - 1, 0.0f32)
                    } else {
                        let old = (base_v + ring[r0 + px]).clamp(-0.25, 1.25);
                        let (pi, nv) = quantize_scalar_nearest(old, n_levels, max_idx_f, inv_max);
                        (pi, old - nv)
                    };
                    out_idx[lrow + x] = pi as u8;
                    if err != 0.0 && factor > 0.0 {
                        for &(dx, dy, kw) in &k_taps[..nt] {
                            let ni = ((y + dy) & 3) * rstride + ((px as isize + dx * dir) as usize);
                            ring[ni] = (ring[ni] + err * kw).clamp(-1.0, 1.0);
                        }
                    }
                }
            }
        }

        if write_rgb {
            let out_rgb = &mut scratch.out_grid_rgb[..gcount * 3];
            for i in 0..gcount {
                let c = pal[out_idx[i] as usize];
                out_rgb[i * 3] = c.r;
                out_rgb[i * 3 + 1] = c.g;
                out_rgb[i * 3 + 2] = c.b;
            }
        }
        return;
    }

    if cfg.algorithm == Algorithm::Riemersma {
        if scratch.last_hilbert_idx_dim != (gw, gh) {
            scratch.hilbert_idx_cache = hilbert_indices(gw, gh);
            scratch.last_hilbert_idx_dim = (gw, gh);
        }
        let weights = riemersma_weights();
        let mut history = [0.0f32; 16];
        let mut head = 0usize;
        let luma = &scratch.grid_luma[..gcount];
        let out_idx = &mut scratch.out_grid_idx[..gcount];

        for &idx_u32 in &scratch.hilbert_idx_cache {
            let idx = idx_u32 as usize;
            let base_v = luma[idx];
            let (pi, err) = if lock_black && base_v <= 0.0 {
                (0usize, 0.0f32)
            } else if lock_white && base_v >= 1.0 {
                (n_levels - 1, 0.0f32)
            } else {
                let mut acc_err = 0.0f32;
                for (k, &w) in weights.iter().enumerate() {
                    acc_err += history[(head + k) & 15] * w;
                }
                let val = (base_v + acc_err * strength).clamp(-0.25, 1.25);
                let (pi, new_val) = quantize_scalar_nearest(val, n_levels, max_idx_f, inv_max);
                (pi, val - new_val)
            };
            out_idx[idx] = pi as u8;
            history[head] = err;
            head = (head + 1) & 15;
        }

        if write_rgb {
            let out_rgb = &mut scratch.out_grid_rgb[..gcount * 3];
            for i in 0..gcount {
                let c = pal[out_idx[i] as usize];
                out_rgb[i * 3] = c.r;
                out_rgb[i * 3 + 1] = c.g;
                out_rgb[i * 3 + 2] = c.b;
            }
        }
        return;
    }

    // Group 1: Ordered / Point-wise (persistent worker pool + hoisted tile!).
    let tile = OrderedTile::for_algo(cfg.algorithm, cfg, seed).unwrap_or(OrderedTile::Threshold);
    let prescaled = match tile {
        OrderedTile::Matrix { f, .. } => build_prescaled_tile_f32(f, strength),
        _ => Vec::new(),
    };
    let luma = &scratch.grid_luma[..gcount];
    let out_idx = &mut scratch.out_grid_idx[..gcount];

    pool::parallel_rows_mut(out_idx, gw, 16, |y0, idx_chunk| {
        let rows = idx_chunk.len() / gw;
        for ly in 0..rows {
            let gy = y0 + ly;
            let l_row = &luma[gy * gw..(gy + 1) * gw];
            let i_row = &mut idx_chunk[ly * gw..(ly + 1) * gw];
            match tile {
                OrderedTile::Matrix { dim, mask, .. } => {
                    let t_row = &prescaled[(gy & mask) * dim..(gy & mask) * dim + dim];
                    for gx in 0..gw {
                        i_row[gx] = quantize_scalar_ordered_prescaled(
                            l_row[gx],
                            n_levels,
                            max_idx_f,
                            t_row[gx & mask],
                        ) as u8;
                    }
                }
                OrderedTile::Ign => {
                    for gx in 0..gw {
                        let t = (0.5
                            + (interleaved_gradient_noise(gx as u32, gy as u32) - 0.5) * strength)
                            .clamp(0.0, 1.0);
                        i_row[gx] =
                            quantize_scalar_ordered_prescaled(l_row[gx], n_levels, max_idx_f, t)
                                as u8;
                    }
                }
                OrderedTile::WhiteNoise(s) => {
                    for gx in 0..gw {
                        let t = (0.5 + (white_noise(gx as u32, gy as u32, s) - 0.5) * strength)
                            .clamp(0.0, 1.0);
                        i_row[gx] =
                            quantize_scalar_ordered_prescaled(l_row[gx], n_levels, max_idx_f, t)
                                as u8;
                    }
                }
                OrderedTile::Threshold => {
                    for gx in 0..gw {
                        i_row[gx] =
                            quantize_scalar_ordered_prescaled(l_row[gx], n_levels, max_idx_f, 0.5)
                                as u8;
                    }
                }
            }
        }
    });

    if write_rgb {
        let out_rgb = &mut scratch.out_grid_rgb[..gcount * 3];
        let o_idx = &scratch.out_grid_idx[..gcount];
        pool::parallel_rows_mut(out_rgb, gw * 3, 16, |y0, rgb_chunk| {
            let rows = rgb_chunk.len() / (gw * 3);
            for ly in 0..rows {
                let gy = y0 + ly;
                let ir = &o_idx[gy * gw..(gy + 1) * gw];
                let rr = rgb_chunk[ly * gw * 3..(ly + 1) * gw * 3]
                    .as_chunks_mut::<3>()
                    .0;
                for gx in 0..gw {
                    let c = pal[ir[gx] as usize];
                    rr[gx] = [c.r, c.g, c.b];
                }
            }
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn dither_rgb_channels(
    gw: usize,
    gh: usize,
    levels: u8,
    cfg: &DitherConfig,
    seed: u64,
    strength: f32,
    lock_black: bool,
    lock_white: bool,
    scratch: &mut DitherScratch,
) {
    let n_levels = levels.clamp(2, 16) as usize;
    let gcount = gw * gh;
    let max_idx_f = (n_levels - 1) as f32;
    let inv_max = 1.0 / max_idx_f;

    if let Some((div, taps)) = error_kernel(cfg.algorithm) {
        let factor = strength / div;
        let serpentine = cfg.serpentine;
        const PAD: usize = 4;
        let rstride = gw + PAD * 2;

        // Precompute tap array.
        let mut k_taps = [(0isize, 0usize, 0.0f32); 16];
        let nt = taps.len().min(16);
        for (i, tap) in taps.iter().take(nt).enumerate() {
            k_taps[i] = (tap.dx, tap.dy as usize, tap.weight * factor);
        }

        // Parallelize R, G, and B channels concurrently across 3 workers (100% safe Rust!).
        let src_rgb = &scratch.grid_rgb[..gcount * 3];
        let is_fs = cfg.algorithm == Algorithm::FloydSteinberg;

        let run_ch = |ch: usize| -> Vec<u8> {
            let mut out_plane = vec![0u8; gcount];
            let mut ring = vec![0.0f32; rstride * 4];
            let k7 = 7.0 * factor;
            let k3 = 3.0 * factor;
            let k5 = 5.0 * factor;
            let k1 = 1.0 * factor;

            for y in 0..gh {
                let r_clear = ((y + 3) & 3) * rstride;
                ring[r_clear..r_clear + rstride].fill(0.0);
                let reverse = serpentine && (y & 1 == 1);
                let dir: isize = if reverse { -1 } else { 1 };
                let r0 = (y & 3) * rstride;
                let r1 = ((y + 1) & 3) * rstride;
                let lrow = y * gw;

                for step in 0..gw {
                    let x = if reverse { gw - 1 - step } else { step };
                    let idx = lrow + x;
                    let base_v = src_rgb[idx * 3 + ch];
                    let px = x + PAD;
                    let (q_u8, err) = if lock_black && base_v <= 0.0 {
                        (0u8, 0.0f32)
                    } else if lock_white && base_v >= 1.0 {
                        (255u8, 0.0f32)
                    } else {
                        let old = (base_v + ring[r0 + px]).clamp(-0.25, 1.25);
                        let (_, nv) = quantize_scalar_nearest(old, n_levels, max_idx_f, inv_max);
                        ((nv * 255.0).round() as u8, old - nv)
                    };
                    out_plane[idx] = q_u8;
                    if err != 0.0 && factor > 0.0 {
                        if is_fs {
                            if !reverse {
                                ring[r0 + px + 1] = (ring[r0 + px + 1] + err * k7).clamp(-1.0, 1.0);
                                ring[r1 + px - 1] = (ring[r1 + px - 1] + err * k3).clamp(-1.0, 1.0);
                                ring[r1 + px] = (ring[r1 + px] + err * k5).clamp(-1.0, 1.0);
                                ring[r1 + px + 1] = (ring[r1 + px + 1] + err * k1).clamp(-1.0, 1.0);
                            } else {
                                ring[r0 + px - 1] = (ring[r0 + px - 1] + err * k7).clamp(-1.0, 1.0);
                                ring[r1 + px + 1] = (ring[r1 + px + 1] + err * k3).clamp(-1.0, 1.0);
                                ring[r1 + px] = (ring[r1 + px] + err * k5).clamp(-1.0, 1.0);
                                ring[r1 + px - 1] = (ring[r1 + px - 1] + err * k1).clamp(-1.0, 1.0);
                            }
                        } else {
                            for &(dx, dy, kw) in &k_taps[..nt] {
                                let ni =
                                    ((y + dy) & 3) * rstride + ((px as isize + dx * dir) as usize);
                                ring[ni] = (ring[ni] + err * kw).clamp(-1.0, 1.0);
                            }
                        }
                    }
                }
            }
            out_plane
        };

        let mut pr = Vec::new();
        let mut pg = Vec::new();
        let mut pb = Vec::new();
        pool::join3(|| pr = run_ch(0), || pg = run_ch(1), || pb = run_ch(2));
        let stride = gw * 3;
        pool::parallel_rows_mut(
            &mut scratch.out_grid_rgb[..gcount * 3],
            stride,
            16,
            |y0, chunk| {
                let rows = chunk.len() / stride;
                for ly in 0..rows {
                    let row_off = (y0 + ly) * gw;
                    let dst = chunk[ly * stride..(ly + 1) * stride].as_chunks_mut::<3>().0;
                    for (x, slot) in dst.iter_mut().enumerate().take(gw) {
                        let i = row_off + x;
                        *slot = [pr[i], pg[i], pb[i]];
                    }
                }
            },
        );
        return;
    }

    if cfg.algorithm == Algorithm::Riemersma {
        if scratch.last_hilbert_idx_dim != (gw, gh) {
            scratch.hilbert_idx_cache = hilbert_indices(gw, gh);
            scratch.last_hilbert_idx_dim = (gw, gh);
        }
        let weights = riemersma_weights();
        let mut hist = [[0.0f32; 16]; 3];
        let mut head = 0usize;

        for &idx_u32 in &scratch.hilbert_idx_cache {
            let idx = idx_u32 as usize;
            for (ch, ch_hist) in hist.iter_mut().enumerate() {
                let base_v = scratch.grid_rgb[idx * 3 + ch];
                let (q_u8, err) = if lock_black && base_v <= 0.0 {
                    (0u8, 0.0f32)
                } else if lock_white && base_v >= 1.0 {
                    (255u8, 0.0f32)
                } else {
                    let mut acc = 0.0f32;
                    for (k, &w) in weights.iter().enumerate() {
                        acc += ch_hist[(head + k) & 15] * w;
                    }
                    let val = (base_v + acc * strength).clamp(-0.25, 1.25);
                    let (_, new_val) = quantize_scalar_nearest(val, n_levels, max_idx_f, inv_max);
                    ((new_val * 255.0).round() as u8, val - new_val)
                };
                scratch.out_grid_rgb[idx * 3 + ch] = q_u8;
                ch_hist[head] = err;
            }
            head = (head + 1) & 15;
        }
        return;
    }

    // Group 1: Ordered / Point-wise per channel in parallel!
    let tile = OrderedTile::for_algo(cfg.algorithm, cfg, seed).unwrap_or(OrderedTile::Threshold);
    let prescaled = match tile {
        OrderedTile::Matrix { f, .. } => build_prescaled_tile_f32(f, strength),
        _ => Vec::new(),
    };
    let mut level_u8 = [0u8; 16];
    for (i, slot) in level_u8.iter_mut().enumerate().take(n_levels) {
        *slot = ((i as f32 / max_idx_f) * 255.0).round() as u8;
    }
    let src_rgb = &scratch.grid_rgb[..gcount * 3];
    let stride = gw * 3;

    pool::parallel_rows_mut(
        &mut scratch.out_grid_rgb[..gcount * 3],
        stride,
        16,
        |y0, out_chunk| {
            let rows = out_chunk.len() / stride;
            for ly in 0..rows {
                let gy = y0 + ly;
                let s_row = src_rgb[gy * stride..(gy + 1) * stride].as_chunks::<3>().0;
                let o_row = out_chunk[ly * stride..(ly + 1) * stride]
                    .as_chunks_mut::<3>()
                    .0;
                let t_row = match tile {
                    OrderedTile::Matrix { dim, mask, .. } => {
                        &prescaled[(gy & mask) * dim..(gy & mask) * dim + dim]
                    }
                    _ => &[],
                };
                for gx in 0..gw {
                    let adj_t = match tile {
                        OrderedTile::Matrix { mask, .. } => t_row[gx & mask],
                        OrderedTile::Ign => (0.5
                            + (interleaved_gradient_noise(gx as u32, gy as u32) - 0.5) * strength)
                            .clamp(0.0, 1.0),
                        OrderedTile::WhiteNoise(s) => (0.5
                            + (white_noise(gx as u32, gy as u32, s) - 0.5) * strength)
                            .clamp(0.0, 1.0),
                        OrderedTile::Threshold => 0.5,
                    };
                    let px = s_row[gx];
                    o_row[gx] = [
                        level_u8
                            [quantize_scalar_ordered_prescaled(px[0], n_levels, max_idx_f, adj_t)],
                        level_u8
                            [quantize_scalar_ordered_prescaled(px[1], n_levels, max_idx_f, adj_t)],
                        level_u8
                            [quantize_scalar_ordered_prescaled(px[2], n_levels, max_idx_f, adj_t)],
                    ];
                }
            }
        },
    );
}

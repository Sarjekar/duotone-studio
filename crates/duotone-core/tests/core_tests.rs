use duotone_core::color::Rgb;
use duotone_core::config::{
    Algorithm, AlphaMode, BayerSize, ColorMode, DitherConfig, GridMode, HalftoneSize, OutputFormat,
    PhotoAdjustments, PixelShape,
};
use duotone_core::dither::{DitherScratch, dither_image, error_kernel};
use duotone_core::gif_codec::{decode_gif, encode_gif, inspect_gif};
use duotone_core::matrices::{BLUE_NOISE_DIM, bayer_raw, blue_noise_64, hilbert_order};
use duotone_core::media::{MediaKind, encode_dither_output_png, resolve_output_path};
use duotone_core::png_codec::{adler32, crc32, parse_png_header};
use std::collections::HashSet;
use std::path::Path;

fn make_gradient_rgba(w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let r = ((x * 255) / w.max(1).saturating_sub(1).max(1)) as u8;
            let g = ((y * 255) / h.max(1).saturating_sub(1).max(1)) as u8;
            let b = (((x + y) * 255) / (w + h).max(2)) as u8;
            out.extend_from_slice(&[r, g, b, 255]);
        }
    }
    out
}

#[test]
fn bayer_is_exact_permutation() {
    for dim in [2usize, 4, 8, 16] {
        let raw = bayer_raw(dim);
        assert_eq!(raw.len(), dim * dim);
        let set: HashSet<u32> = raw.into_iter().collect();
        assert_eq!(set.len(), dim * dim);
    }
}

#[test]
fn void_and_cluster_is_exact_permutation_and_blue_noise_shaped() {
    let bn = blue_noise_64();
    assert_eq!(bn.len(), BLUE_NOISE_DIM * BLUE_NOISE_DIM);
    let mut ranks: HashSet<u32> = HashSet::with_capacity(bn.len());
    for &v in bn {
        assert!((0.0..=1.0).contains(&v));
        let rank = (v * (bn.len() as f32) - 0.5).round() as u32;
        ranks.insert(rank);
    }
    assert_eq!(
        ranks.len(),
        bn.len(),
        "Blue noise must be a full permutation"
    );

    // Check low-frequency suppression: 50% thresholded tile should have balanced 4×4 blocks.
    let mut max_block_dev = 0f32;
    for by in (0..64).step_by(8) {
        for bx in (0..64).step_by(8) {
            let mut sum = 0u32;
            for dy in 0..8 {
                for dx in 0..8 {
                    if bn[(by + dy) * 64 + (bx + dx)] < 0.5 {
                        sum += 1;
                    }
                }
            }
            let dev = ((sum as f32 / 64.0) - 0.5).abs();
            if dev > max_block_dev {
                max_block_dev = dev;
            }
        }
    }
    assert!(
        max_block_dev < 0.25,
        "Expected uniform blue-noise distribution across 8x8 blocks, got max dev {max_block_dev}"
    );
}

#[test]
fn error_diffusion_kernel_sums_are_exact() {
    let expected: &[(Algorithm, f32, f32)] = &[
        (Algorithm::FloydSteinberg, 16.0, 16.0),
        (Algorithm::FalseFloydSteinberg, 8.0, 8.0),
        (Algorithm::Atkinson, 8.0, 6.0), // 6/8 non-conserving
        (Algorithm::JarvisJudiceNinke, 48.0, 48.0),
        (Algorithm::Stucki, 42.0, 42.0),
        (Algorithm::Burkes, 32.0, 32.0),
        (Algorithm::Sierra3, 32.0, 32.0),
        (Algorithm::Sierra2, 16.0, 16.0),
        (Algorithm::SierraLite, 4.0, 4.0),
        (Algorithm::ShiauFan, 16.0, 16.0),
        (Algorithm::StevensonArce, 200.0, 200.0),
    ];
    for &(algo, exp_div, exp_sum) in expected {
        let (div, taps) = error_kernel(algo).expect("kernel missing");
        let sum: f32 = taps.iter().map(|t| t.weight).sum();
        assert_eq!(div, exp_div, "divisor mismatch for {algo:?}");
        assert_eq!(sum, exp_sum, "weight sum mismatch for {algo:?}");
    }
}

#[test]
fn riemersma_hilbert_covers_arbitrary_rect_once() {
    for &(w, h) in &[(1usize, 1), (2, 2), (7, 5), (19, 13), (32, 17)] {
        let coords = hilbert_order(w, h);
        assert_eq!(coords.len(), w * h);
        let uniq: HashSet<(usize, usize)> = coords.into_iter().collect();
        assert_eq!(uniq.len(), w * h);
    }
}

#[test]
fn all_18_algorithms_preserve_strict_2_color_duotone_invariant() {
    let w = 64u32;
    let h = 48u32;
    let img = make_gradient_rgba(w, h);
    let ink = Rgb::new(0x08, 0x25, 0xD8);
    let paper = Rgb::new(0xE2, 0xFB, 0xE8);
    let mut scratch = DitherScratch::new();

    for &algo in Algorithm::ALL {
        let cfg = DitherConfig {
            algorithm: algo,
            color_mode: ColorMode::Duotone { ink, paper },
            ..DitherConfig::default()
        };
        let out = dither_image(&img, w, h, &cfg, 0, &mut scratch);
        let mut colors = HashSet::new();
        for px in out.rgba.as_chunks::<4>().0 {
            colors.insert(Rgb::new(px[0], px[1], px[2]));
        }
        assert!(
            colors.len() <= 2,
            "Algorithm {algo:?} produced {} colors instead of <= 2",
            colors.len()
        );
        for c in colors {
            assert!(c == ink || c == paper, "Unexpected color {c} from {algo:?}");
        }

        // Verify 1-bit indexed PNG encoding.
        let png = encode_dither_output_png(&out).expect("PNG encode failed");
        let hdr = parse_png_header(&png).expect("PNG header parse failed");
        assert_eq!(hdr.color_type, 3, "Expected indexed PLTE PNG");
        assert_eq!(hdr.bit_depth, 1, "Expected 1-bit PNG for Duotone");
    }
}

#[test]
fn multitone_palette_and_pixel_shapes_keep_exact_colors() {
    let w = 64u32;
    let h = 64u32;
    let img = make_gradient_rgba(w, h);
    let pal = vec![
        Rgb::new(0x0F, 0x38, 0x0F),
        Rgb::new(0x30, 0x62, 0x30),
        Rgb::new(0x8B, 0xAC, 0x0F),
        Rgb::new(0x9B, 0xBC, 0x0F),
    ];
    let pal_set: HashSet<Rgb> = pal.iter().copied().collect();
    let mut scratch = DitherScratch::new();

    for shape in [PixelShape::Square, PixelShape::Round, PixelShape::Diamond] {
        let cfg = DitherConfig {
            color_mode: ColorMode::Palette {
                colors: pal.clone(),
            },
            grid_mode: GridMode::PixelSize(4),
            pixel_shape: shape,
            pixel_gap: 20.0,
            ..DitherConfig::default()
        };
        let out = dither_image(&img, w, h, &cfg, 0, &mut scratch);
        let mut seen = HashSet::new();
        for px in out.rgba.as_chunks::<4>().0 {
            seen.insert(Rgb::new(px[0], px[1], px[2]));
        }
        assert!(seen.len() <= pal.len());
        for c in seen {
            assert!(pal_set.contains(&c), "Unexpected color {c} for {shape:?}");
        }
        let png = encode_dither_output_png(&out).expect("2-bit PNG encode failed");
        let hdr = parse_png_header(&png).expect("PNG parse failed");
        assert_eq!(hdr.color_type, 3);
        assert_eq!(hdr.bit_depth, 2);
    }
}

#[test]
fn edge_sizes_and_strength_bounds_never_panic() {
    let mut scratch = DitherScratch::new();
    for &(w, h) in &[(1u32, 1), (2, 2), (17, 13)] {
        let img = make_gradient_rgba(w, h);
        for strength in [0.0f32, 100.0, 200.0] {
            let cfg = DitherConfig {
                strength,
                bayer_size: BayerSize::B16,
                halftone_size: HalftoneSize::H4,
                photo: PhotoAdjustments {
                    black_point: 80.0,
                    white_point: 40.0, // Intentionally inverted; must clamp cleanly!
                    ..PhotoAdjustments::default()
                },
                ..DitherConfig::default()
            };
            let out = dither_image(&img, w, h, &cfg, 0, &mut scratch);
            assert_eq!(out.width, w);
            assert_eq!(out.height, h);
            assert_eq!(out.rgba.len(), (w * h * 4) as usize);
        }
    }
}

#[test]
fn black_and_white_point_flat_lock() {
    let w = 16u32;
    let h = 16u32;
    let dark = [20u8, 20, 20, 255].repeat((w * h) as usize);
    let light = [235u8, 235, 235, 255].repeat((w * h) as usize);
    let ink = Rgb::new(0x10, 0x20, 0x30);
    let paper = Rgb::new(0xF0, 0xF5, 0xFF);
    let cfg = DitherConfig {
        color_mode: ColorMode::Duotone { ink, paper },
        photo: PhotoAdjustments {
            black_point: 20.0,
            white_point: 80.0,
            ..PhotoAdjustments::default()
        },
        ..DitherConfig::default()
    };
    let mut scratch = DitherScratch::new();
    let out_dark = dither_image(&dark, w, h, &cfg, 0, &mut scratch);
    for px in out_dark.rgba.as_chunks::<4>().0 {
        assert_eq!(Rgb::new(px[0], px[1], px[2]), ink);
    }
    let out_light = dither_image(&light, w, h, &cfg, 0, &mut scratch);
    for px in out_light.rgba.as_chunks::<4>().0 {
        assert_eq!(Rgb::new(px[0], px[1], px[2]), paper);
    }
}

#[test]
fn gif89a_round_trip_and_min_code_size_invariant() {
    let w = 16u16;
    let h = 16u16;
    let ink = Rgb::new(0x08, 0x25, 0xD8);
    let paper = Rgb::new(0xE2, 0xFB, 0xE8);
    let mut f0 = vec![0u8; (w * h) as usize];
    let mut f1 = vec![1u8; (w * h) as usize];
    for y in 0..h as usize {
        for x in 0..w as usize {
            f0[y * w as usize + x] = ((x + y) & 1) as u8;
            f1[y * w as usize + x] = if x < 8 { 0 } else { 1 };
        }
    }
    let bytes = encode_gif(w, h, &[ink, paper], 3, &[(&f0, 5), (&f1, 12)]).expect("encode_gif");
    let info = inspect_gif(&bytes).expect("inspect_gif");
    assert_eq!(info.gct_size, 2);
    assert_eq!(info.loop_count, Some(3));
    assert_eq!(info.delays_cs, vec![5, 12]);
    for mcs in info.min_code_sizes {
        assert!(mcs >= 2, "GIF LZW min_code_size must be >= 2, got {mcs}");
    }

    let decoded = decode_gif(&bytes).expect("decode_gif");
    assert_eq!(decoded.frames.len(), 2);
    assert_eq!(decoded.loop_count, 3);
    assert_eq!(decoded.frames[0].delay_ms, 50);
    assert_eq!(decoded.frames[1].delay_ms, 120);
    // Exact pixel equality check!
    for i in 0..(w as usize * h as usize) {
        let exp0 = if f0[i] == 0 { ink } else { paper };
        let got0 = Rgb::new(
            decoded.frames[0].rgba[i * 4],
            decoded.frames[0].rgba[i * 4 + 1],
            decoded.frames[0].rgba[i * 4 + 2],
        );
        assert_eq!(got0, exp0);
        let exp1 = if f1[i] == 0 { ink } else { paper };
        let got1 = Rgb::new(
            decoded.frames[1].rgba[i * 4],
            decoded.frames[1].rgba[i * 4 + 1],
            decoded.frames[1].rgba[i * 4 + 2],
        );
        assert_eq!(got1, exp1);
    }
}

#[test]
fn jpeg_match_redirects_to_lossless_png() {
    let cfg = DitherConfig {
        output_format: OutputFormat::Match,
        ..DitherConfig::default()
    };
    let (out, redirected) =
        resolve_output_path(Path::new("photo.jpg"), None, MediaKind::Image, &cfg);
    assert!(redirected);
    assert_eq!(out.extension().and_then(|e| e.to_str()), Some("png"));
}

#[test]
fn png_checksums_match_standard_vectors() {
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
}

#[test]
fn alpha_preserve_and_recommended_reset_work() {
    let cfg_def = DitherConfig::recommended_for(1280, 720);
    assert_eq!(cfg_def.grid_mode, GridMode::PixelSize(2));
    assert_eq!(cfg_def.algorithm, Algorithm::Bayer);
    assert_eq!(cfg_def.bayer_size, BayerSize::B8);
    assert_eq!(cfg_def.pixel_shape, PixelShape::Square);

    let cfg_alpha = DitherConfig {
        alpha_mode: AlphaMode::PreserveAlpha,
        ..DitherConfig::default()
    };
    let img = [128u8, 128, 128, 100].repeat(16);
    let mut scratch = DitherScratch::new();
    let out = dither_image(&img, 4, 4, &cfg_alpha, 0, &mut scratch);
    let png = encode_dither_output_png(&out).expect("RGBA PNG");
    let hdr = parse_png_header(&png).expect("IHDR");
    assert_eq!(hdr.color_type, 6, "Expected 32-bit RGBA PNG");
}

//! Reproducible DSP & codec benchmark suite for Duotone Studio v1.1.0 BEFORE/AFTER audits.
//! Run with: `cargo test --offline --release -p duotone-core --test bench_v11 -- --ignored --nocapture`

use duotone_core::color::Rgb;
use duotone_core::config::{
    Algorithm, BayerSize, ColorMode, DitherConfig, GridMode, PALETTE_PRESETS, PhotoAdjustments,
};
use duotone_core::dither::{
    DitherScratch, dither_image, dither_rgba_frame, dither_rgba_frame_preview,
};
use duotone_core::gif_codec::encode_gif;
use duotone_core::media::encode_dither_output_png;
use duotone_core::png_codec::{encode_rgb_png, write_png_file};
use duotone_core::win_metrics::ProcessMetrics;
use std::fs;
use std::path::Path;
use std::time::Instant;

fn make_synth_rgba(w: u32, h: u32) -> Vec<u8> {
    let mut src = vec![0u8; (w as usize) * (h as usize) * 4];
    for y in 0..h {
        let ny = y as f32 / h.max(1) as f32;
        for x in 0..w {
            let nx = x as f32 / w.max(1) as f32;
            let wave = ((nx * 19.0).sin() * (ny * 13.0).cos() * 0.5 + 0.5) * 90.0;
            let radial = (1.0 - ((nx - 0.5).powi(2) + (ny - 0.5).powi(2)).sqrt() * 1.4).max(0.0);
            let r = (nx * 180.0 + radial * 75.0).clamp(0.0, 255.0) as u8;
            let g = (ny * 170.0 + wave * 0.8).clamp(0.0, 255.0) as u8;
            let b = (((1.0 - nx) * 140.0) + radial * 90.0 + wave * 0.25).clamp(0.0, 255.0) as u8;
            let p = ((y * w + x) * 4) as usize;
            src[p] = r;
            src[p + 1] = g;
            src[p + 2] = b;
            src[p + 3] = 255;
        }
    }
    src
}

fn median_ms(mut samples: Vec<f64>) -> f64 {
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    samples[samples.len() / 2]
}

fn bench_case(
    name: &str,
    label: &str,
    src: &[u8],
    w: u32,
    h: u32,
    cfg: &DitherConfig,
    scratch: &mut DitherScratch,
    dst: &mut [u8],
) -> (f64, f64, f64) {
    // 2 warmup runs.
    for i in 0..2u64 {
        dither_rgba_frame(src, w, h, cfg, i, scratch, dst, w, h);
    }
    let mut times = Vec::with_capacity(9);
    for i in 0..9u64 {
        let t0 = Instant::now();
        dither_rgba_frame(src, w, h, cfg, i, scratch, dst, w, h);
        times.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    let med = median_ms(times);
    let fps = 1000.0 / med.max(1e-6);
    let rss = ProcessMetrics::snapshot().rss_mb();
    println!("{name:26} | {label:8} ({w}x{h}) | {med:7.2} ms | {fps:8.1} fps | RSS {rss:6.1} MB");
    (med, fps, rss)
}

#[test]
#[ignore]
fn bench_v11_suite() {
    let mut scratch = DitherScratch::new();
    let resolutions = [
        ("500x500", 500u32, 500u32),
        ("720p", 1280, 720),
        ("1080p", 1920, 1080),
        ("4K", 3840, 2160),
    ];

    println!("=== Duotone Studio DSP Benchmark Suite (median of 9 runs, 2 warmup) ===");
    println!(
        "WORKLOAD                   | RES      (WxH)       |   MEDIAN   |     FPS      |    RSS"
    );
    println!(
        "---------------------------+----------------------+------------+--------------+-----------"
    );

    for &(label, w, h) in &resolutions {
        let src = make_synth_rgba(w, h);
        let mut dst = vec![255u8; (w as usize) * (h as usize) * 4];

        let bayer_s1 = DitherConfig {
            algorithm: Algorithm::Bayer,
            bayer_size: BayerSize::B8,
            grid_mode: GridMode::PixelSize(1),
            ..DitherConfig::default()
        };
        bench_case(
            "Bayer 8x8 (scale=1)",
            label,
            &src,
            w,
            h,
            &bayer_s1,
            &mut scratch,
            &mut dst,
        );

        let bayer_auto = DitherConfig::recommended_for(w, h);
        bench_case(
            "Bayer 8x8 (auto-scale)",
            label,
            &src,
            w,
            h,
            &bayer_auto,
            &mut scratch,
            &mut dst,
        );

        let bn_s1 = DitherConfig {
            algorithm: Algorithm::BlueNoise,
            grid_mode: GridMode::PixelSize(1),
            ..DitherConfig::default()
        };
        bench_case(
            "Blue Noise (scale=1)",
            label,
            &src,
            w,
            h,
            &bn_s1,
            &mut scratch,
            &mut dst,
        );

        let mut bn_auto = DitherConfig::recommended_for(w, h);
        bn_auto.algorithm = Algorithm::BlueNoise;
        bench_case(
            "Blue Noise (auto-scale)",
            label,
            &src,
            w,
            h,
            &bn_auto,
            &mut scratch,
            &mut dst,
        );

        let fs_s1 = DitherConfig {
            algorithm: Algorithm::FloydSteinberg,
            serpentine: true,
            grid_mode: GridMode::PixelSize(1),
            ..DitherConfig::default()
        };
        bench_case(
            "Floyd-Steinberg (scale=1)",
            label,
            &src,
            w,
            h,
            &fs_s1,
            &mut scratch,
            &mut dst,
        );

        let mut fs_auto = DitherConfig::recommended_for(w, h);
        fs_auto.algorithm = Algorithm::FloydSteinberg;
        fs_auto.serpentine = true;
        bench_case(
            "Floyd-Steinberg (auto)",
            label,
            &src,
            w,
            h,
            &fs_auto,
            &mut scratch,
            &mut dst,
        );

        let mut riem_auto = DitherConfig::recommended_for(w, h);
        riem_auto.algorithm = Algorithm::Riemersma;
        bench_case(
            "Riemersma (auto-scale)",
            label,
            &src,
            w,
            h,
            &riem_auto,
            &mut scratch,
            &mut dst,
        );

        let multi_s1 = DitherConfig {
            algorithm: Algorithm::Bayer,
            bayer_size: BayerSize::B8,
            color_mode: ColorMode::Palette {
                colors: PALETTE_PRESETS[2].colors.to_vec(),
            },
            grid_mode: GridMode::PixelSize(1),
            ..DitherConfig::default()
        };
        bench_case(
            "Multi-Tone 4-Col (s=1)",
            label,
            &src,
            w,
            h,
            &multi_s1,
            &mut scratch,
            &mut dst,
        );

        let rgb_s1 = DitherConfig {
            algorithm: Algorithm::Bayer,
            bayer_size: BayerSize::B8,
            color_mode: ColorMode::RgbChannels {
                levels: 2,
                saturation: 100.0,
            },
            grid_mode: GridMode::PixelSize(1),
            ..DitherConfig::default()
        };
        bench_case(
            "RGB Per-Channel (s=1)",
            label,
            &src,
            w,
            h,
            &rgb_s1,
            &mut scratch,
            &mut dst,
        );

        let photo_s1 = DitherConfig {
            algorithm: Algorithm::Bayer,
            bayer_size: BayerSize::B8,
            grid_mode: GridMode::PixelSize(1),
            photo: PhotoAdjustments {
                exposure: 0.4,
                contrast: 25.0,
                gamma: 1.2,
                highlights: -20.0,
                shadows: 20.0,
                blur: 25.0,
                sharpen: 30.0,
                linear_light: true,
                ..PhotoAdjustments::default()
            },
            ..DitherConfig::default()
        };
        bench_case(
            "Full Photo Stack (s=1)",
            label,
            &src,
            w,
            h,
            &photo_s1,
            &mut scratch,
            &mut dst,
        );
        println!(
            "---------------------------+----------------------+------------+--------------+-----------"
        );
    }

    // Codec benchmarks at 1080p.
    let (cw, ch) = (1920u32, 1080u32);
    let src_1080 = make_synth_rgba(cw, ch);
    let dither_cfg = DitherConfig {
        algorithm: Algorithm::Bayer,
        bayer_size: BayerSize::B8,
        grid_mode: GridMode::PixelSize(1),
        ..DitherConfig::default()
    };
    let out_1080 = dither_image(&src_1080, cw, ch, &dither_cfg, 0, &mut scratch);
    let idx_1080 = out_1080.indices.as_deref().expect("indices missing");
    let pal = [Rgb::new(0x08, 0x25, 0xD8), Rgb::new(0xE2, 0xFB, 0xE8)];

    // PNG 1080p 1-bit encode (median of 9).
    let _ = encode_dither_output_png(&out_1080).unwrap();
    let mut png_times = Vec::with_capacity(9);
    let mut png_bytes = 0usize;
    for _ in 0..9 {
        let t0 = Instant::now();
        let b = encode_dither_output_png(&out_1080).unwrap();
        png_bytes = b.len();
        png_times.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    let png_med = median_ms(png_times);

    // GIF 1080p 2-color single-frame encode (median of 9).
    let _ = encode_gif(cw as u16, ch as u16, &pal, 0, &[(idx_1080, 10)]).unwrap();
    let mut gif_times = Vec::with_capacity(9);
    let mut gif_bytes = 0usize;
    for _ in 0..9 {
        let t0 = Instant::now();
        let b = encode_gif(cw as u16, ch as u16, &pal, 0, &[(idx_1080, 10)]).unwrap();
        gif_bytes = b.len();
        gif_times.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    let gif_med = median_ms(gif_times);

    println!("\n=== Codec Benchmarks (1080p 1920x1080, median of 9 runs) ===");
    println!("PNG 1-bit PLTE encode : {png_med:7.2} ms | size = {png_bytes} bytes");
    println!("GIF 2-color frame enc : {gif_med:7.2} ms | size = {gif_bytes} bytes");

    // Zero-alloc preview / video-pipe entry point (`dither_rgba_frame_preview`).
    println!("\n=== Zero-Alloc Preview Path (`dither_rgba_frame_preview`, median of 9 runs) ===");
    for &(label, w, h) in &resolutions {
        let src = make_synth_rgba(w, h);
        let mut dst = vec![255u8; (w as usize) * (h as usize) * 4];
        let bayer_s1 = DitherConfig {
            algorithm: Algorithm::Bayer,
            bayer_size: BayerSize::B8,
            grid_mode: GridMode::PixelSize(1),
            ..DitherConfig::default()
        };
        let bayer_auto = DitherConfig::recommended_for(w, h);
        let bn_s1 = DitherConfig {
            algorithm: Algorithm::BlueNoise,
            grid_mode: GridMode::PixelSize(1),
            ..DitherConfig::default()
        };
        let fs_s1 = DitherConfig {
            algorithm: Algorithm::FloydSteinberg,
            serpentine: true,
            grid_mode: GridMode::PixelSize(1),
            ..DitherConfig::default()
        };
        for (name, cfg) in [
            ("Bayer 8x8 prev (s=1)", &bayer_s1),
            ("Bayer 8x8 prev (auto)", &bayer_auto),
            ("Blue Noise prev (s=1)", &bn_s1),
            ("Floyd-Stb prev (s=1)", &fs_s1),
        ] {
            for i in 0..2u64 {
                dither_rgba_frame_preview(&src, w, h, cfg, i, &mut scratch, &mut dst, w, h);
            }
            let mut times = Vec::with_capacity(9);
            for i in 0..9u64 {
                let t0 = Instant::now();
                dither_rgba_frame_preview(&src, w, h, cfg, i, &mut scratch, &mut dst, w, h);
                times.push(t0.elapsed().as_secs_f64() * 1000.0);
            }
            let med = median_ms(times);
            let fps = 1000.0 / med.max(1e-6);
            println!("{name:26} | {label:8} ({w}x{h}) | {med:7.2} ms | {fps:8.1} fps");
        }
    }

    // Save deterministic 1080p synthetic fixture for GUI benchmarks if .verify-tmp exists or create it.
    let fix_dir = Path::new(".verify-tmp");
    let _ = fs::create_dir_all(fix_dir);
    let fix_path = fix_dir.join("bench_1080p.png");
    if !fix_path.exists() {
        let mut rgb = Vec::with_capacity((cw as usize) * (ch as usize) * 3);
        for px in src_1080.as_chunks::<4>().0 {
            rgb.push(px[0]);
            rgb.push(px[1]);
            rgb.push(px[2]);
        }
        if let Ok(p) = encode_rgb_png(cw, ch, &rgb) {
            let _ = write_png_file(&fix_path, &p);
        }
    }
}

use duotone_core::color::Rgb;
use duotone_core::config::{Algorithm, ColorMode, DitherConfig, GridMode, VideoQuality};
use duotone_core::dither::{DitherScratch, dither_image, dither_rgba_frame};
use duotone_core::gif_codec::{decode_gif, inspect_gif, lzw_encode};
use duotone_core::media::render_file;
use duotone_core::pe_audit::{audit_pe64_file, is_allowed_windows_system_dll};
use duotone_core::png_codec::{encode_rgb_png, write_png_file};
use duotone_core::win_job::{discover_ffmpeg, probe_video, spawn_video_decoder};
use duotone_core::win_metrics::ProcessMetrics;
use duotone_core::win_wic::decode_image_wic;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Instant;

/// Builds a synthetic GIF89a exercising sub-frame rects, transparency, 0 ms delay,
/// loop count 2, and all 4 disposal methods (Any=0, Keep=1, Background=2, Previous=3).
fn build_complex_test_gif() -> Vec<u8> {
    let w = 128u16;
    let h = 96u16;
    let mut out = Vec::new();
    out.extend_from_slice(b"GIF89a");
    out.extend_from_slice(&w.to_le_bytes());
    out.extend_from_slice(&h.to_le_bytes());
    out.push(0x80 | (1 << 4) | 1); // 4-color GCT
    out.push(0); // bg index
    out.push(0);
    // Palette: 0=navy (transparent on subframes), 1=cyan, 2=emerald, 3=white
    out.extend_from_slice(&[
        0x0A, 0x24, 0x56, // 0
        0x22, 0xB8, 0xF0, // 1
        0x2C, 0xD9, 0x8A, // 2
        0xF4, 0xFB, 0xFF, // 3
    ]);
    // NETSCAPE2.0 loop count = 2.
    out.extend_from_slice(&[
        0x21, 0xFF, 0x0B, b'N', b'E', b'T', b'S', b'C', b'A', b'P', b'E', b'2', b'.', b'0', 0x03,
        0x01, 2, 0, 0,
    ]);

    let emit_frame = |buf: &mut Vec<u8>,
                      left: u16,
                      top: u16,
                      fw: u16,
                      fh: u16,
                      disposal: u8,
                      delay_cs: u16,
                      trans: Option<u8>,
                      pixels: &[u8]| {
        let mut flags = (disposal & 7) << 2;
        let t_idx = if let Some(ti) = trans {
            flags |= 1;
            ti
        } else {
            0
        };
        buf.extend_from_slice(&[0x21, 0xF9, 0x04, flags]);
        buf.extend_from_slice(&delay_cs.to_le_bytes());
        buf.push(t_idx);
        buf.push(0);
        buf.push(0x2C);
        buf.extend_from_slice(&left.to_le_bytes());
        buf.extend_from_slice(&top.to_le_bytes());
        buf.extend_from_slice(&fw.to_le_bytes());
        buf.extend_from_slice(&fh.to_le_bytes());
        buf.push(0);
        buf.push(2); // min_code_size = 2
        let lzw = lzw_encode(pixels, 2);
        for chunk in lzw.chunks(255) {
            buf.push(chunk.len() as u8);
            buf.extend_from_slice(chunk);
        }
        buf.push(0);
    };

    // Frame 0 (full canvas gradient, disposal Any=0, delay 0 ms -> clamps to 20 ms).
    let mut f0 = vec![0u8; (w as usize) * (h as usize)];
    for y in 0..h as usize {
        for x in 0..w as usize {
            f0[y * w as usize + x] = (((x + y) * 3) / (w as usize + h as usize)).min(3) as u8;
        }
    }
    emit_frame(&mut out, 0, 0, w, h, 0, 0, None, &f0);

    // Frame 1 (sub-frame, disposal Keep=1, transparent index 0, delay 8 cs).
    let sw = 48u16;
    let sh = 48u16;
    let mut f1 = vec![0u8; (sw as usize) * (sh as usize)];
    for y in 0..sh as usize {
        for x in 0..sw as usize {
            let dx = x as f32 - 24.0;
            let dy = y as f32 - 24.0;
            if dx * dx + dy * dy <= 20.0 * 20.0 {
                f1[y * sw as usize + x] = if (x + y) % 3 == 0 { 3 } else { 1 };
            }
        }
    }
    emit_frame(&mut out, 16, 20, sw, sh, 1, 8, Some(0), &f1);

    // Frame 2 (sub-frame, disposal Background=2, transparent index 0, delay 10 cs).
    let mut f2 = vec![0u8; (sw as usize) * (sh as usize)];
    for y in 0..sh as usize {
        for x in 0..sw as usize {
            if (x.abs_diff(24) + y.abs_diff(24)) <= 20 {
                f2[y * sw as usize + x] = 2;
            }
        }
    }
    emit_frame(&mut out, 64, 24, sw, sh, 2, 10, Some(0), &f2);

    // Frame 3 (sub-frame, disposal Previous=3, transparent index 0, delay 12 cs).
    let f3 = vec![3u8; (sw as usize) * (sh as usize)];
    emit_frame(&mut out, 40, 12, sw, sh, 3, 12, Some(0), &f3);

    // Frame 4 (restored check, full canvas tint).
    let f4 = vec![1u8; (sw as usize) * (sh as usize)];
    emit_frame(&mut out, 8, 8, sw, sh, 0, 10, None, &f4);

    out.push(0x3B);
    out
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
#[ignore]
fn gate1_wic_roundtrip_all_pngs() {
    let dir = workspace_root().join(".verify-tmp/gate1");
    let mut count = 0usize;
    for entry in fs::read_dir(&dir).expect("gate1 dir missing") {
        let p = entry.unwrap().path();
        if p.extension().is_some_and(|e| e == "png") {
            let (w, h, rgba) = decode_image_wic(&p).expect("WIC decode failed");
            assert_eq!(w, 1280);
            assert_eq!(h, 809);
            assert_eq!(rgba.len(), (w * h * 4) as usize);
            count += 1;
        }
    }
    assert!(count >= 13, "Expected >= 13 Gate 1 PNGs, verified {count}");
    println!("WIC round-trip verified {count}/13 Gate 1 PNGs cleanly.");
}

#[test]
#[ignore]
fn gate2_gif_and_video_and_benchmarks() {
    let root = workspace_root().join(".verify-tmp/gate2");
    fs::create_dir_all(&root).unwrap();

    // 1. Complex GIF round-trip test.
    let src_gif = root.join("complex_src.gif");
    let src_bytes = build_complex_test_gif();
    fs::write(&src_gif, &src_bytes).unwrap();
    let decoded_src = decode_gif(&src_bytes).expect("decode complex src gif");
    assert_eq!(decoded_src.frames.len(), 5);
    assert_eq!(decoded_src.loop_count, 2);
    assert_eq!(
        decoded_src.frames[0].delay_ms, 20,
        "0ms delay must clamp to 20ms"
    );

    let out_gif = root.join("complex_duotone.gif");
    let cfg = DitherConfig {
        algorithm: Algorithm::Bayer,
        grid_mode: GridMode::PixelSize(1),
        ..DitherConfig::default()
    };
    let cancel = AtomicBool::new(false);
    render_file(&src_gif, Some(&out_gif), &cfg, &cancel, |_| {}).expect("render gif");

    let out_bytes = fs::read(&out_gif).unwrap();
    let info = inspect_gif(&out_bytes).expect("inspect out gif");
    assert_eq!(info.gct_size, 2, "Expected 2-color GCT");
    assert_eq!(info.loop_count, Some(2));
    assert_eq!(info.frame_count, 5);
    for mcs in &info.min_code_sizes {
        assert_eq!(*mcs, 2, "Expected LZW min_code_size == 2 for 2-color GIF");
    }
    // Round-trip through BOTH our decoder AND Windows WIC.
    let rt = decode_gif(&out_bytes).expect("rt decode gif");
    assert_eq!(rt.frames.len(), 5);
    let (ww, wh, _) = decode_image_wic(&out_gif).expect("WIC decode 2-color GIF");
    assert_eq!((ww, wh), (128, 96));

    // Export frame 0 and frame 2 PNGs for visual inspection.
    for fi in [0usize, 2, 3] {
        let mut rgb = Vec::with_capacity(128 * 96 * 3);
        for px in rt.frames[fi].rgba.as_chunks::<4>().0 {
            rgb.extend_from_slice(&[px[0], px[1], px[2]]);
        }
        let png = encode_rgb_png(128, 96, &rgb).unwrap();
        write_png_file(&root.join(format!("gif_frame{fi}.png")), &png).unwrap();
    }
    println!(
        "GIF Gate 2 PASS: gct={}, min_code_sizes={:?}, delays_cs={:?}, loop={:?}",
        info.gct_size, info.min_code_sizes, info.delays_cs, info.loop_count
    );

    // 2. Video tests (if local FFmpeg exists).
    if let Some(tools) = discover_ffmpeg() {
        let vid_1080 = root.join("src_1080p.mp4");
        let vid_odd = root.join("src_odd.mp4");
        // Verify bit-exact match on lossless (libx264rgb) & archive (ffv1 gbrp).
        let out_lossless = root.join("out_lossless.mkv");
        let out_archive = root.join("out_archive.mkv");
        let out_high444 = root.join("out_high444.mkv");
        let out_compat = root.join("out_compat.mp4");
        let out_vid_gif = root.join("out_video.gif");

        if vid_1080.exists() {
            let vcfg = DitherConfig {
                algorithm: Algorithm::Bayer,
                grid_mode: GridMode::PixelSize(2),
                video_quality: VideoQuality::Lossless,
                ..DitherConfig::default()
            };
            render_file(&vid_1080, Some(&out_lossless), &vcfg, &cancel, |_| {}).expect("lossless");
            let mut acfg = vcfg.clone();
            acfg.video_quality = VideoQuality::Archive;
            render_file(&vid_1080, Some(&out_archive), &acfg, &cancel, |_| {}).expect("archive");
            let mut hcfg = vcfg.clone();
            hcfg.video_quality = VideoQuality::High444;
            render_file(&vid_1080, Some(&out_high444), &hcfg, &cancel, |_| {}).expect("high444");

            // Prove bit-exact equality on frame 0 of lossless & archive!
            let (mut d_src, _j0) =
                spawn_video_decoder(&tools, &vid_1080, 1920, 1080, None, None).unwrap();
            let mut src_f0 = vec![0u8; 1920 * 1080 * 3];
            d_src
                .stdout
                .take()
                .unwrap()
                .read_exact(&mut src_f0)
                .unwrap();
            let _ = d_src.wait();
            let mut src_rgba = vec![255u8; 1920 * 1080 * 4];
            for (i, c) in src_f0.as_chunks::<3>().0.iter().enumerate() {
                src_rgba[i * 4] = c[0];
                src_rgba[i * 4 + 1] = c[1];
                src_rgba[i * 4 + 2] = c[2];
            }
            let mut scratch = DitherScratch::new();
            let ref_out = dither_image(&src_rgba, 1920, 1080, &vcfg, 0, &mut scratch);
            let mut ref_rgb = vec![0u8; 1920 * 1080 * 3];
            for (i, px) in ref_out.rgba.as_chunks::<4>().0.iter().enumerate() {
                ref_rgb[i * 3] = px[0];
                ref_rgb[i * 3 + 1] = px[1];
                ref_rgb[i * 3 + 2] = px[2];
            }

            for (label, path) in [("lossless", &out_lossless), ("archive", &out_archive)] {
                let (mut dec, _j) =
                    spawn_video_decoder(&tools, path, 1920, 1080, None, None).unwrap();
                let mut got_rgb = vec![0u8; 1920 * 1080 * 3];
                dec.stdout.take().unwrap().read_exact(&mut got_rgb).unwrap();
                let _ = dec.wait();
                assert_eq!(got_rgb, ref_rgb, "{label} output was NOT bit-exact!");
                let info_v = probe_video(&tools, path).unwrap();
                assert!(info_v.has_audio, "{label} must preserve audio!");
                println!(
                    "Video {label}: BIT-EXACT match confirmed, audio={:?}",
                    info_v.audio_codec
                );
            }
            let hinfo = probe_video(&tools, &out_high444).unwrap();
            assert!(hinfo.has_audio);
            println!(
                "Video high444: PASS ({}x{}, audio={:?})",
                hinfo.width, hinfo.height, hinfo.audio_codec
            );
        }

        if vid_odd.exists() {
            let ccfg = DitherConfig {
                algorithm: Algorithm::Bayer,
                grid_mode: GridMode::PixelSize(2),
                video_quality: VideoQuality::Compat,
                color_mode: ColorMode::Duotone {
                    ink: Rgb::new(0x08, 0x25, 0xD8),
                    paper: Rgb::new(0xE2, 0xFB, 0xE8),
                },
                ..DitherConfig::default()
            };
            render_file(&vid_odd, Some(&out_compat), &ccfg, &cancel, |_| {}).expect("compat odd");
            let cinfo = probe_video(&tools, &out_compat).unwrap();
            assert_eq!(cinfo.width % 2, 0);
            assert_eq!(cinfo.height % 2, 0);
            assert!(cinfo.has_audio);
            println!(
                "Video compat odd-dim: PASS ({}x{}, audio={:?})",
                cinfo.width, cinfo.height, cinfo.audio_codec
            );

            let mut gcfg = ccfg.clone();
            gcfg.video_quality = VideoQuality::Gif { fps: Some(15) };
            render_file(&vid_odd, Some(&out_vid_gif), &gcfg, &cancel, |_| {}).expect("vid->gif");
            let vg = inspect_gif(&fs::read(&out_vid_gif).unwrap()).unwrap();
            assert_eq!(vg.gct_size, 2);
            assert_eq!(vg.min_code_sizes[0], 2);
            // Save a frame PNG for visual inspection.
            let dec_vg = decode_gif(&fs::read(&out_vid_gif).unwrap()).unwrap();
            let mut rgb = Vec::with_capacity((dec_vg.width * dec_vg.height * 3) as usize);
            for px in dec_vg.frames[0].rgba.as_chunks::<4>().0 {
                rgb.extend_from_slice(&[px[0], px[1], px[2]]);
            }
            write_png_file(
                &root.join("video_gif_frame0.png"),
                &encode_rgb_png(dec_vg.width, dec_vg.height, &rgb).unwrap(),
            )
            .unwrap();
            println!("Video->GIF: PASS ({} frames, gct=2, mcs=2)", vg.frame_count);
        }
    }

    // 3. Multicore throughput benchmark (release mode!).
    let mut scratch = DitherScratch::new();
    let cfg_bench = DitherConfig::default();
    println!("\n=== Pure-Rust Multicore Benchmarks (Bayer 8x8, 1-Bit Duotone) ===");
    for &(label, bw, bh, iters) in &[
        ("500x500", 500u32, 500u32, 30usize),
        ("720p", 1280, 720, 20),
        ("1080p", 1920, 1080, 15),
        ("4K", 3840, 2160, 8),
    ] {
        let mut src = vec![0u8; (bw * bh * 4) as usize];
        for y in 0..bh {
            for x in 0..bw {
                let p = ((y * bw + x) * 4) as usize;
                src[p] = ((x * 255) / bw) as u8;
                src[p + 1] = ((y * 255) / bh) as u8;
                src[p + 2] = (((x + y) * 127) / (bw + bh)) as u8;
                src[p + 3] = 255;
            }
        }
        let mut dst = vec![255u8; (bw * bh * 4) as usize];
        // Warmup.
        dither_rgba_frame(&src, bw, bh, &cfg_bench, 0, &mut scratch, &mut dst, bw, bh);
        let t0 = Instant::now();
        for i in 0..iters {
            dither_rgba_frame(
                &src,
                bw,
                bh,
                &cfg_bench,
                i as u64,
                &mut scratch,
                &mut dst,
                bw,
                bh,
            );
        }
        let ms = t0.elapsed().as_secs_f64() * 1000.0 / iters as f64;
        let fps = 1000.0 / ms;
        let m = ProcessMetrics::snapshot();
        println!(
            "BENCH {label:8} ({bw}x{bh}): {ms:6.2} ms/frame | {fps:7.1} fps | RSS {:.1} MB",
            m.rss_mb()
        );
    }

    // 4. Mid-render cancellation test on 1080p video.
    if let Some(_tools) = discover_ffmpeg()
        && root.join("src_1080p.mp4").exists()
    {
        let cancel_flag = AtomicBool::new(false);
        let out_cancel = root.join("cancelled.mkv");
        let ccfg = DitherConfig {
            video_quality: VideoQuality::Lossless,
            ..DitherConfig::default()
        };
        let res = render_file(
            &root.join("src_1080p.mp4"),
            Some(&out_cancel),
            &ccfg,
            &cancel_flag,
            |p| {
                if p.done >= 5 {
                    cancel_flag.store(true, std::sync::atomic::Ordering::SeqCst);
                }
            },
        );
        assert!(res.is_err(), "Cancelled export must return Err");
        assert!(!out_cancel.exists(), "Cancelled output file must not exist");
        let leftovers: Vec<_> = fs::read_dir(&root)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "Found leftover .tmp files: {leftovers:?}"
        );
        println!("Cancellation audit PASS: 0 leftover .tmp files.");
    }
}

#[test]
#[ignore]
fn gate3_pe64_audit_release_binaries() {
    let dir = workspace_root().join("dist/duotone-v1.1.0-windows-x64");
    for (name, expected_subsys) in [("duotone.exe", 2u16), ("duotone-cli.exe", 3u16)] {
        let p = dir.join(name);
        let rep = audit_pe64_file(&p).expect("PE64 audit failed");
        println!("\n=== PE64 Audit: {name} ===");
        println!("  Machine:   0x{:04X}", rep.machine);
        println!(
            "  Subsystem: {} (expected {})",
            rep.subsystem, expected_subsys
        );
        println!(
            "  .rsrc:     {} (types={:?})",
            rep.has_rsrc_section, rep.rsrc_types
        );
        println!(
            "  VerAuth:   {} | VerNum: {}",
            rep.version_contains_author, rep.version_contains_version
        );
        println!("  PMv2 DPI:  {}", rep.manifest_has_per_monitor_v2);
        println!("  Imports:   {:?}", rep.imports);

        assert_eq!(rep.machine, 0x8664);
        assert_eq!(rep.subsystem, expected_subsys);
        assert!(rep.has_rsrc_section, "{name} missing .rsrc section");
        for req_type in [3u32, 14, 16, 24] {
            assert!(
                rep.rsrc_types.contains(&req_type),
                "{name} missing .rsrc type {req_type}"
            );
        }
        assert!(
            rep.version_contains_author,
            "{name} missing Sarjekar in RT_VERSION"
        );
        assert!(
            rep.version_contains_version,
            "{name} missing 1.1.0 in RT_VERSION"
        );
        assert!(
            rep.manifest_has_per_monitor_v2,
            "{name} missing PerMonitorV2 in manifest"
        );

        for dll in &rep.imports {
            let lower = dll.to_ascii_lowercase();
            assert!(!lower.contains("libwinpthread"), "Forbidden DLL: {dll}");
            assert!(!lower.contains("libgcc"), "Forbidden DLL: {dll}");
            assert!(!lower.contains("libstdc++"), "Forbidden DLL: {dll}");
            assert!(!lower.contains("libc++"), "Forbidden DLL: {dll}");
            assert!(!lower.contains("libunwind"), "Forbidden DLL: {dll}");
            assert!(!lower.contains("vcruntime140"), "Forbidden DLL: {dll}");
            assert!(
                is_allowed_windows_system_dll(dll),
                "Unexpected non-system DLL import in {name}: {dll}"
            );
        }
    }
    println!("\nPE64 Audit PASS on both release executables!");
}

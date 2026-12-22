mod args;

use args::{CliOptions, parse_args, print_help, strip_drag_path};
use duotone_core::config::{Algorithm, DitherConfig, GridMode, OutputFormat, VideoQuality};
use duotone_core::media::{MediaKind, detect_media_kind, render_file};
use duotone_core::win_metrics::ProcessMetrics;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

static CANCELLED: AtomicBool = AtomicBool::new(false);

const CTRL_C_EVENT: u32 = 0;
const CTRL_BREAK_EVENT: u32 = 1;

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn SetConsoleCtrlHandler(
        handler: Option<unsafe extern "system" fn(u32) -> i32>,
        add: i32,
    ) -> i32;
}

unsafe extern "system" fn ctrl_handler(ctrl_type: u32) -> i32 {
    if ctrl_type == CTRL_C_EVENT || ctrl_type == CTRL_BREAK_EVENT {
        CANCELLED.store(true, Ordering::SeqCst);
        return 1;
    }
    0
}

fn main() {
    unsafe {
        let _ = SetConsoleCtrlHandler(Some(ctrl_handler), 1);
    }

    let raw_args: Vec<_> = std::env::args_os().skip(1).collect();
    if raw_args.is_empty() {
        let code = run_interactive();
        std::process::exit(code);
    }

    let opts = match parse_args(raw_args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("Error: {e}\nRun with --help for usage.");
            std::process::exit(2);
        }
    };

    if opts.show_help {
        print_help();
        return;
    }
    if opts.show_version {
        println!(
            "duotone-cli {} (Copyright (c) 2026 Sarjekar)",
            env!("CARGO_PKG_VERSION")
        );
        return;
    }
    if opts.interactive || opts.input.is_none() {
        let code = run_interactive();
        std::process::exit(code);
    }

    let code = run_single(&opts);
    std::process::exit(code);
}

fn run_single(opts: &CliOptions) -> i32 {
    let Some(ref input) = opts.input else {
        eprintln!("Error: Missing input path.");
        return 2;
    };
    if !input.exists() {
        eprintln!("Error: Input file not found: {}", input.display());
        return 1;
    }

    let start = Instant::now();
    let mut last_print = Instant::now();
    let quiet = opts.quiet || opts.json;

    // BUG-CORE-08 fix: apply smart recommended auto-scale when user omitted --scale/--grid-width.
    let mut cfg = opts.cfg.clone();
    if !opts.has_explicit_scale {
        let dims = match detect_media_kind(input) {
            MediaKind::Image => duotone_core::media::load_image(input)
                .ok()
                .map(|i| (i.width, i.height)),
            MediaKind::Gif => duotone_core::media::load_gif(input)
                .ok()
                .map(|g| (g.width, g.height)),
            MediaKind::Video => duotone_core::media::try_probe_video(input)
                .ok()
                .map(|v| (v.width, v.height)),
        };
        if let Some((w, h)) = dims {
            cfg.grid_mode = GridMode::PixelSize(DitherConfig::recommended_scale(w, h));
        }
    }

    let res = render_file(input, opts.output.as_deref(), &cfg, &CANCELLED, |p| {
        if quiet {
            return;
        }
        if last_print.elapsed().as_millis() >= 120 || Some(p.done) == p.total {
            last_print = Instant::now();
            let m = ProcessMetrics::snapshot();
            if let Some(total) = p.total {
                let rem = total.saturating_sub(p.done) as f64;
                let eta = if p.fps > 0.01 { rem / p.fps } else { 0.0 };
                eprint!(
                    "\rRendering {}/{} | {:.1} fps | ETA {:.1}s | RSS {:.1} MB   ",
                    p.done,
                    total,
                    p.fps,
                    eta,
                    m.rss_mb()
                );
            } else {
                eprint!(
                    "\rRendering {} frames | {:.1} fps | RSS {:.1} MB   ",
                    p.done,
                    p.fps,
                    m.rss_mb()
                );
            }
            let _ = io::stderr().flush();
        }
    });

    if !quiet && start.elapsed().as_millis() >= 50 {
        eprintln!();
    }

    match res {
        Ok(summary) => {
            if opts.json {
                let kind_s = match summary.kind {
                    MediaKind::Image => "image",
                    MediaKind::Gif => "gif",
                    MediaKind::Video => "video",
                };
                println!(
                    r#"{{"status":"ok","kind":"{kind_s}","input":"{}","output":"{}","in_width":{},"in_height":{},"out_width":{},"out_height":{},"frames":{},"elapsed_ms":{:.2},"redirected_from_lossy":{}}}"#,
                    json_escape(&summary.input.display().to_string()),
                    json_escape(&summary.output.display().to_string()),
                    summary.in_width,
                    summary.in_height,
                    summary.out_width,
                    summary.out_height,
                    summary.frames,
                    summary.elapsed_ms,
                    summary.redirected_from_lossy
                );
            } else if !opts.quiet {
                if let Some(n) = summary.notice {
                    eprintln!("Note: {n}");
                }
                println!(
                    "Done -> {} ({}x{}, {} frame{}, {:.1} ms)",
                    summary.output.display(),
                    summary.out_width,
                    summary.out_height,
                    summary.frames,
                    if summary.frames == 1 { "" } else { "s" },
                    summary.elapsed_ms
                );
            }
            0
        }
        Err(e) => {
            if CANCELLED.load(Ordering::Relaxed) || e == "Cancelled" {
                eprintln!("\nCancelled.");
                130
            } else {
                eprintln!("Error: {e}");
                1
            }
        }
    }
}

fn run_interactive() -> i32 {
    println!("============================================================");
    println!(
        "  DUOTONE STUDIO CLI v{} — Copyright (c) 2026 Sarjekar",
        env!("CARGO_PKG_VERSION")
    );
    println!("  1-Bit & Multi-Tone Dither Studio (Zero-Dependency Rust)");
    println!("============================================================");
    let stdin = io::stdin();
    let mut line = String::new();

    print!("\nDrag & drop or type an image / GIF / video path (or 'q' to quit):\n> ");
    let _ = io::stdout().flush();
    if stdin.lock().read_line(&mut line).is_err() {
        return 1;
    }
    let cleaned = strip_drag_path(&line);
    if cleaned.is_empty() || cleaned.eq_ignore_ascii_case("q") {
        return 0;
    }
    let input = PathBuf::from(&cleaned);
    if !input.exists() {
        eprintln!("Error: File not found: {}", input.display());
        return 1;
    }

    let kind = detect_media_kind(&input);
    let mut cfg = DitherConfig::default();
    if kind == MediaKind::Image
        && let Ok(img) = duotone_core::media::load_image(&input)
    {
        cfg = DitherConfig::recommended_for(img.width, img.height);
    }

    println!("\nRecommended defaults:");
    println!("  Mode:      1-Bit Duotone (Cobalt Mint #0825D8 / #E2FBE8)");
    println!("  Algorithm: {} (8x8)", cfg.algorithm.display_name());
    if let GridMode::PixelSize(s) = cfg.grid_mode {
        println!("  Pixel Size: {s} px (Square)");
    }
    println!("\nPress [Enter] to render, [c] to customize, or [q] to quit:");
    print!("> ");
    let _ = io::stdout().flush();
    line.clear();
    if stdin.lock().read_line(&mut line).is_err() {
        return 1;
    }
    let choice = line.trim().to_ascii_lowercase();
    if choice == "q" {
        return 0;
    }
    if choice == "c" {
        print!(
            "Algorithm (bayer / halftone / blue-noise / floyd-steinberg / atkinson / riemersma) [bayer]: "
        );
        let _ = io::stdout().flush();
        line.clear();
        let _ = stdin.lock().read_line(&mut line);
        if !line.trim().is_empty()
            && let Some(a) = Algorithm::parse(line.trim())
        {
            cfg.algorithm = a;
        }
        print!("Pixel size (1..64) [auto]: ");
        let _ = io::stdout().flush();
        line.clear();
        let _ = stdin.lock().read_line(&mut line);
        if let Ok(px) = line.trim().parse::<u32>() {
            cfg.grid_mode = GridMode::PixelSize(px.clamp(1, 64));
        }
        if kind == MediaKind::Video {
            print!("Video quality (lossless / archive / high444 / compat / gif) [lossless]: ");
            let _ = io::stdout().flush();
            line.clear();
            let _ = stdin.lock().read_line(&mut line);
            if !line.trim().is_empty()
                && let Some(q) = VideoQuality::parse(line.trim(), Some(24))
            {
                cfg.video_quality = q;
            }
        }
        cfg.output_format = OutputFormat::Auto;
    }

    let opts = CliOptions {
        input: Some(input),
        cfg,
        ..CliOptions::default()
    };
    run_single(&opts)
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

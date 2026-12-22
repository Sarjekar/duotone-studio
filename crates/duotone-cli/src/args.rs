use duotone_core::color::Rgb;
use duotone_core::config::{
    Algorithm, AlphaMode, BayerSize, ColorMode, DitherConfig, GridMode, HalftoneSize, OutputFormat,
    OutputSizing, PixelShape, VideoQuality, find_duotone_preset, find_palette_preset,
};
use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Clone, Debug, Default)]
pub(crate) struct CliOptions {
    pub input: Option<PathBuf>,
    pub output: Option<PathBuf>,
    pub interactive: bool,
    pub json: bool,
    pub quiet: bool,
    pub show_help: bool,
    pub show_version: bool,
    pub cfg: DitherConfig,
    pub gif_fps: Option<u32>,
    pub out_width: Option<u32>,
    pub out_height: Option<u32>,
    pub has_explicit_scale: bool,
    pub quality_str: Option<String>,
}

pub(crate) fn parse_args(args: Vec<OsString>) -> Result<CliOptions, String> {
    let mut opts = CliOptions::default();
    let mut color_mode_name: Option<String> = None;
    let mut ink: Option<Rgb> = None;
    let mut paper: Option<Rgb> = None;
    let mut swap = false;
    let mut palette_colors: Option<Vec<Rgb>> = None;
    let mut rgb_levels: u8 = 2;
    let mut saturation: f32 = 100.0;

    let mut i = 0usize;
    while i < args.len() {
        let raw = args[i].to_string_lossy();
        let flag = raw.as_ref();

        let next_val = |idx: &mut usize, name: &str| -> Result<String, String> {
            *idx += 1;
            if *idx >= args.len() {
                return Err(format!("Missing value for {name}"));
            }
            Ok(args[*idx].to_string_lossy().into_owned())
        };

        match flag {
            "-h" | "--help" => {
                opts.show_help = true;
                return Ok(opts);
            }
            "-V" | "--version" => {
                opts.show_version = true;
                return Ok(opts);
            }
            "--interactive" => opts.interactive = true,
            "--json" => opts.json = true,
            "-q" | "--quiet" => opts.quiet = true,
            "--swap" => swap = true,
            "--linear-light" => opts.cfg.photo.linear_light = true,
            "--invert" => opts.cfg.photo.invert = true,
            "--serpentine" => {
                if let Some(next) = args.get(i + 1) {
                    let s = next.to_string_lossy().to_ascii_lowercase();
                    if s == "true" || s == "1" || s == "on" {
                        opts.cfg.serpentine = true;
                        i += 1;
                    } else if s == "false" || s == "0" || s == "off" {
                        opts.cfg.serpentine = false;
                        i += 1;
                    } else {
                        opts.cfg.serpentine = true;
                    }
                } else {
                    opts.cfg.serpentine = true;
                }
            }
            "--no-serpentine" => opts.cfg.serpentine = false,
            "--animate-noise" => opts.cfg.animate_noise = true,
            "-i" | "--input" => {
                i += 1;
                if i >= args.len() {
                    return Err("Missing value for --input".into());
                }
                opts.input = Some(PathBuf::from(strip_drag_path(&args[i].to_string_lossy())));
            }
            "-o" | "--output" => {
                i += 1;
                if i >= args.len() {
                    return Err("Missing value for --output".into());
                }
                opts.output = Some(PathBuf::from(strip_drag_path(&args[i].to_string_lossy())));
            }
            "--color-mode" => {
                color_mode_name = Some(next_val(&mut i, "--color-mode")?.to_ascii_lowercase());
            }
            "--palette" => {
                let s = next_val(&mut i, "--palette")?;
                if let Some(p) = find_palette_preset(&s) {
                    palette_colors = Some(p.colors.to_vec());
                } else {
                    let mut cols = Vec::new();
                    for part in s.split(',') {
                        let part = part.trim();
                        if !part.is_empty() {
                            cols.push(Rgb::parse_hex(part)?);
                        }
                    }
                    if cols.len() < 2 || cols.len() > 16 {
                        return Err("--palette must have 2..=16 hex colors or preset name".into());
                    }
                    palette_colors = Some(cols);
                }
            }
            "--preset" => {
                let s = next_val(&mut i, "--preset")?;
                if let Some(p) = find_duotone_preset(&s) {
                    ink = Some(p.ink);
                    paper = Some(p.paper);
                    color_mode_name = Some("duotone".into());
                } else if let Some(p) = find_palette_preset(&s) {
                    palette_colors = Some(p.colors.to_vec());
                    color_mode_name = Some("palette".into());
                } else {
                    return Err(format!("Unknown preset: {s}"));
                }
            }
            "--ink" | "--fg" => {
                let s = next_val(&mut i, flag)?;
                ink = Some(Rgb::parse_hex(&s)?);
            }
            "--paper" | "--bg" => {
                let s = next_val(&mut i, flag)?;
                paper = Some(Rgb::parse_hex(&s)?);
            }
            "--rgb-levels" => {
                let s = next_val(&mut i, "--rgb-levels")?;
                rgb_levels = s
                    .parse::<u8>()
                    .map_err(|_| format!("Invalid --rgb-levels: {s}"))?
                    .clamp(2, 16);
            }
            "--saturation" => {
                let s = next_val(&mut i, "--saturation")?;
                saturation = s
                    .parse::<f32>()
                    .map_err(|_| format!("Invalid --saturation: {s}"))?
                    .clamp(0.0, 200.0);
            }
            "--algo" => {
                let s = next_val(&mut i, "--algo")?;
                opts.cfg.algorithm = Algorithm::parse(&s)
                    .ok_or_else(|| format!("Unknown dithering algorithm: {s}"))?;
            }
            "--matrix" => {
                let s = next_val(&mut i, "--matrix")?;
                let n = s
                    .trim_end_matches(|c: char| !c.is_ascii_digit())
                    .split('x')
                    .next()
                    .unwrap_or(&s)
                    .parse::<u32>()
                    .map_err(|_| format!("Invalid --matrix: {s}"))?;
                opts.cfg.bayer_size = BayerSize::from_u32(n)
                    .ok_or_else(|| "Bayer matrix must be 2, 4, 8, or 16".to_string())?;
            }
            "--dot-size" => {
                let s = next_val(&mut i, "--dot-size")?;
                let n = s
                    .split('x')
                    .next()
                    .unwrap_or(&s)
                    .parse::<u32>()
                    .map_err(|_| format!("Invalid --dot-size: {s}"))?;
                opts.cfg.halftone_size = HalftoneSize::from_u32(n)
                    .ok_or_else(|| "Halftone dot-size must be 4 or 8".to_string())?;
            }
            "--strength" => {
                let s = next_val(&mut i, "--strength")?;
                opts.cfg.strength = s
                    .parse::<f32>()
                    .map_err(|_| format!("Invalid --strength: {s}"))?
                    .clamp(0.0, 200.0);
            }
            "--seed" => {
                let s = next_val(&mut i, "--seed")?;
                opts.cfg.seed = s
                    .parse::<u64>()
                    .map_err(|_| format!("Invalid --seed: {s}"))?;
            }
            "--scale" => {
                let s = next_val(&mut i, "--scale")?;
                let px = s
                    .parse::<u32>()
                    .map_err(|_| format!("Invalid --scale: {s}"))?
                    .clamp(1, 64);
                opts.cfg.grid_mode = GridMode::PixelSize(px);
                opts.has_explicit_scale = true;
            }
            "--grid-width" => {
                let s = next_val(&mut i, "--grid-width")?;
                let tw = s
                    .parse::<u32>()
                    .map_err(|_| format!("Invalid --grid-width: {s}"))?
                    .clamp(16, 4096);
                opts.cfg.grid_mode = GridMode::TargetWidth(tw);
                opts.has_explicit_scale = true;
            }
            "--pixel-shape" => {
                let s = next_val(&mut i, "--pixel-shape")?;
                opts.cfg.pixel_shape = PixelShape::parse(&s).ok_or_else(|| {
                    format!("Invalid --pixel-shape: {s} (use square|round|diamond)")
                })?;
            }
            "--pixel-gap" => {
                let s = next_val(&mut i, "--pixel-gap")?;
                opts.cfg.pixel_gap = s
                    .trim_end_matches('%')
                    .parse::<f32>()
                    .map_err(|_| format!("Invalid --pixel-gap: {s}"))?
                    .clamp(0.0, 50.0);
            }
            "--out-width" => {
                let s = next_val(&mut i, "--out-width")?;
                opts.out_width = Some(
                    s.parse::<u32>()
                        .map_err(|_| format!("Invalid --out-width: {s}"))?
                        .clamp(1, 16_384),
                );
            }
            "--out-height" => {
                let s = next_val(&mut i, "--out-height")?;
                opts.out_height = Some(
                    s.parse::<u32>()
                        .map_err(|_| format!("Invalid --out-height: {s}"))?
                        .clamp(1, 16_384),
                );
            }
            "--exposure" => {
                let s = next_val(&mut i, "--exposure")?;
                opts.cfg.photo.exposure = s
                    .parse::<f32>()
                    .map_err(|_| format!("Invalid --exposure: {s}"))?;
            }
            "--brightness" => {
                let s = next_val(&mut i, "--brightness")?;
                opts.cfg.photo.brightness = s
                    .parse::<f32>()
                    .map_err(|_| format!("Invalid --brightness: {s}"))?;
            }
            "--contrast" => {
                let s = next_val(&mut i, "--contrast")?;
                opts.cfg.photo.contrast = s
                    .parse::<f32>()
                    .map_err(|_| format!("Invalid --contrast: {s}"))?;
            }
            "--gamma" => {
                let s = next_val(&mut i, "--gamma")?;
                opts.cfg.photo.gamma = s
                    .parse::<f32>()
                    .map_err(|_| format!("Invalid --gamma: {s}"))?;
            }
            "--highlights" => {
                let s = next_val(&mut i, "--highlights")?;
                opts.cfg.photo.highlights = s
                    .parse::<f32>()
                    .map_err(|_| format!("Invalid --highlights: {s}"))?;
            }
            "--shadows" => {
                let s = next_val(&mut i, "--shadows")?;
                opts.cfg.photo.shadows = s
                    .parse::<f32>()
                    .map_err(|_| format!("Invalid --shadows: {s}"))?;
            }
            "--black-point" => {
                let s = next_val(&mut i, "--black-point")?;
                opts.cfg.photo.black_point = s
                    .trim_end_matches('%')
                    .parse::<f32>()
                    .map_err(|_| format!("Invalid --black-point: {s}"))?;
            }
            "--white-point" => {
                let s = next_val(&mut i, "--white-point")?;
                opts.cfg.photo.white_point = s
                    .trim_end_matches('%')
                    .parse::<f32>()
                    .map_err(|_| format!("Invalid --white-point: {s}"))?;
            }
            "--bias" => {
                let s = next_val(&mut i, "--bias")?;
                opts.cfg.photo.bias = s
                    .parse::<f32>()
                    .map_err(|_| format!("Invalid --bias: {s}"))?;
            }
            "--blur" => {
                let s = next_val(&mut i, "--blur")?;
                opts.cfg.photo.blur = s
                    .parse::<f32>()
                    .map_err(|_| format!("Invalid --blur: {s}"))?;
            }
            "--sharpen" => {
                let s = next_val(&mut i, "--sharpen")?;
                opts.cfg.photo.sharpen = s
                    .parse::<f32>()
                    .map_err(|_| format!("Invalid --sharpen: {s}"))?;
            }
            "--channel-mix" => {
                let s = next_val(&mut i, "--channel-mix")?;
                let parts: Vec<&str> = s.split(',').collect();
                if parts.len() != 3 {
                    return Err("--channel-mix expects R,G,B (e.g. 30,59,11)".into());
                }
                let r = parts[0]
                    .trim()
                    .parse::<f32>()
                    .map_err(|_| "Invalid R in --channel-mix")?;
                let g = parts[1]
                    .trim()
                    .parse::<f32>()
                    .map_err(|_| "Invalid G in --channel-mix")?;
                let b = parts[2]
                    .trim()
                    .parse::<f32>()
                    .map_err(|_| "Invalid B in --channel-mix")?;
                opts.cfg.photo.channel_mix = [r, g, b];
                opts.cfg.photo.use_channel_mix = true;
            }
            "--alpha" => {
                let s = next_val(&mut i, "--alpha")?.to_ascii_lowercase();
                opts.cfg.alpha_mode = match s.as_str() {
                    "preserve" | "keep" | "rgba" => AlphaMode::PreserveAlpha,
                    "flatten" | "paper" | "matte" => AlphaMode::FlattenToPaper,
                    _ => return Err(format!("Invalid --alpha: {s} (use flatten|preserve)")),
                };
            }
            "--quality" => {
                opts.quality_str = Some(next_val(&mut i, "--quality")?);
            }
            "--gif-fps" => {
                let s = next_val(&mut i, "--gif-fps")?;
                if s.eq_ignore_ascii_case("original") || s == "0" {
                    opts.gif_fps = None;
                } else {
                    opts.gif_fps = Some(
                        s.parse::<u32>()
                            .map_err(|_| format!("Invalid --gif-fps: {s}"))?
                            .clamp(1, 60),
                    );
                }
            }
            "--format" => {
                let s = next_val(&mut i, "--format")?;
                opts.cfg.output_format = OutputFormat::parse(&s)
                    .ok_or_else(|| format!("Invalid --format: {s} (use auto|match|png|gif)"))?;
            }
            _ => {
                if flag.starts_with('-') {
                    return Err(format!("Unknown flag: {flag}"));
                }
                if opts.input.is_none() {
                    opts.input = Some(PathBuf::from(strip_drag_path(flag)));
                } else if opts.output.is_none() {
                    opts.output = Some(PathBuf::from(strip_drag_path(flag)));
                } else {
                    return Err(format!("Unexpected positional argument: {flag}"));
                }
            }
        }
        i += 1;
    }

    // Resolve color mode.
    let mode = color_mode_name.unwrap_or_else(|| {
        if palette_colors.is_some() {
            "palette".into()
        } else {
            "duotone".into()
        }
    });
    opts.cfg.color_mode = match mode.as_str() {
        "palette" | "multi" | "multitone" => {
            let mut cols = palette_colors
                .unwrap_or_else(|| duotone_core::config::PALETTE_PRESETS[2].colors.to_vec());
            if swap {
                cols.reverse();
            }
            ColorMode::Palette { colors: cols }
        }
        "rgb" | "rgb-channels" => ColorMode::RgbChannels {
            levels: rgb_levels,
            saturation,
        },
        "duotone" | "1bit" | "1-bit" => {
            let def = duotone_core::config::DUOTONE_PRESETS[0];
            let mut i_c = ink.unwrap_or(def.ink);
            let mut p_c = paper.unwrap_or(def.paper);
            if swap {
                std::mem::swap(&mut i_c, &mut p_c);
            }
            ColorMode::Duotone {
                ink: i_c,
                paper: p_c,
            }
        }
        other => {
            return Err(format!(
                "Unknown --color-mode: {other} (use duotone|palette|rgb)"
            ));
        }
    };

    if let Some(q) = &opts.quality_str {
        opts.cfg.video_quality = VideoQuality::parse(q, opts.gif_fps).ok_or_else(|| {
            format!("Unknown --quality: {q} (use lossless|archive|high444|compat|gif)")
        })?;
    }

    if let (Some(w), Some(h)) = (opts.out_width, opts.out_height) {
        opts.cfg.output_sizing = OutputSizing::Custom(w, h);
    } else if let Some(w) = opts.out_width {
        opts.cfg.output_sizing = OutputSizing::FitWidth(w);
    } else if let Some(h) = opts.out_height {
        opts.cfg.output_sizing = OutputSizing::FitHeight(h);
    }

    Ok(opts)
}

/// Strips Windows drag-and-drop quotes and `file:///` prefixes cleanly.
pub(crate) fn strip_drag_path(raw: &str) -> String {
    let mut s = raw.trim();
    if (s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')) {
        s = &s[1..s.len() - 1];
    }
    if let Some(rest) = s.strip_prefix("file:///") {
        let unescaped = percent_decode(rest);
        return unescaped.replace('/', "\\");
    }
    if let Some(rest) = s.strip_prefix("file://") {
        return percent_decode(rest).replace('/', "\\");
    }
    s.to_string()
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub(crate) fn print_help() {
    println!(
        "Duotone Studio CLI v{} — Copyright (c) 2026 Sarjekar",
        env!("CARGO_PKG_VERSION")
    );
    println!(
        r#"https://github.com/Sarjekar/duotone-studio

USAGE:
  duotone-cli.exe [OPTIONS] -i <INPUT> [-o <OUTPUT>]
  duotone-cli.exe --interactive

COLOR & PALETTE:
  --color-mode <duotone|palette|rgb>   Color mode (default: duotone)
  --preset <name>                      Built-in preset (cobalt-mint, aero-cyan, classic-1bit,
                                       crimson-cream, emerald-paper, amber-obsidian,
                                       risograph-3, gameboy-4, aero-glass-4, mono-8)
  --ink, --fg <#RRGGBB>                Ink color for 1-Bit Duotone
  --paper, --bg <#RRGGBB>              Paper color for 1-Bit Duotone
  --palette <#c1,#c2,...|preset>       2..16 color stops for Multi-Tone mode
  --swap                               Swap Ink <-> Paper (or reverse palette)
  --rgb-levels <2..16>                 Levels per channel in RGB mode (default: 2)
  --saturation <0..200>                Pre-dither saturation % in RGB mode (default: 100)

ALGORITHM & PIXELS:
  --algo <name>                        18 algorithms: bayer, halftone, blue-noise, ign,
                                       white-noise, threshold, floyd-steinberg,
                                       false-floyd-steinberg, atkinson, jarvis-judice-ninke,
                                       stucki, burkes, sierra3, sierra2, sierra-lite,
                                       shiau-fan, stevenson-arce, riemersma
  --matrix <2|4|8|16>                  Bayer matrix size (default: 8)
  --dot-size <4|8>                     Halftone clustered screen size (default: 8)
  --serpentine [true|false]            Serpentine scan for error diffusion (default: true)
  --strength <0..200>                  Universal dither strength % (default: 100)
  --seed <u64>                         White noise seed (default: 42)
  --animate-noise                      Per-frame animated white noise grain
  --scale <1..64>                      Macro pixel size (default: auto)
  --grid-width <16..4096>              Exact horizontal pixel count mode
  --pixel-shape <square|round|diamond> Dot geometry (default: square)
  --pixel-gap <0..50>                  Spacing between dots % (default: 0)
  --out-width <px> --out-height <px>   Explicit output resolution

PHOTO ADJUSTMENTS:
  --exposure <-3..+3>  --brightness <-100..+100>  --contrast <-100..+100>
  --gamma <0.1..5.0>   --highlights <-100..+100>  --shadows <-100..+100>
  --black-point <0..95>  --white-point <5..100>   --bias <-100..+100>
  --blur <0..100>  --sharpen <0..100>  --channel-mix <R,G,B>
  --linear-light   --invert

OUTPUT & MEDIA:
  --alpha <flatten|preserve>           Alpha handling (default: flatten)
  --quality <lossless|archive|high444|compat|gif>
  --gif-fps <original|15|24|30>        FPS cap for video -> GIF
  --format <auto|match|png|gif>        Output format (match redirects .jpg/.jpeg -> .png)
  --json                               Print JSON summary to stdout
  -q, --quiet                          Suppress progress output
  --interactive                        Interactive drag-and-drop prompt

EXIT CODES: 0 success | 1 error | 2 usage | 130 cancelled"#
    );
}

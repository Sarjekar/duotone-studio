use crate::color::Rgb;

/// Built-in 1-Bit Duotone presets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DuotonePreset {
    pub id: &'static str,
    pub name: &'static str,
    pub ink: Rgb,
    pub paper: Rgb,
}

pub const DUOTONE_PRESETS: &[DuotonePreset] = &[
    DuotonePreset {
        id: "cobalt-mint",
        name: "Cobalt Mint",
        ink: Rgb::new(0x08, 0x25, 0xD8),
        paper: Rgb::new(0xE2, 0xFB, 0xE8),
    },
    DuotonePreset {
        id: "aero-cyan",
        name: "Aero Cyan",
        ink: Rgb::new(0x00, 0x52, 0xA3),
        paper: Rgb::new(0xE5, 0xFA, 0xFF),
    },
    DuotonePreset {
        id: "classic-1bit",
        name: "Classic 1-Bit",
        ink: Rgb::new(0x00, 0x00, 0x00),
        paper: Rgb::new(0xFF, 0xFF, 0xFF),
    },
    DuotonePreset {
        id: "crimson-cream",
        name: "Crimson Cream",
        ink: Rgb::new(0xC4, 0x1E, 0x3A),
        paper: Rgb::new(0xF7, 0xF1, 0xE1),
    },
    DuotonePreset {
        id: "emerald-paper",
        name: "Emerald Paper",
        ink: Rgb::new(0x04, 0x6A, 0x38),
        paper: Rgb::new(0xF4, 0xF1, 0xE8),
    },
    DuotonePreset {
        id: "amber-obsidian",
        name: "Amber Obsidian",
        ink: Rgb::new(0x14, 0x10, 0x09),
        paper: Rgb::new(0xFF, 0xC2, 0x4B),
    },
];

pub fn find_duotone_preset(name: &str) -> Option<DuotonePreset> {
    let key = name.trim().to_ascii_lowercase().replace([' ', '_'], "-");
    DUOTONE_PRESETS
        .iter()
        .copied()
        .find(|p| p.id == key || p.name.to_ascii_lowercase().replace(' ', "-") == key)
}

/// Built-in Multi-Tone Palette presets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PalettePreset {
    pub id: &'static str,
    pub name: &'static str,
    pub colors: &'static [Rgb],
}

const PAL_RISO_3: &[Rgb] = &[
    Rgb::new(0x0B, 0x2A, 0x6F),
    Rgb::new(0xE8, 0x3F, 0x6F),
    Rgb::new(0xFB, 0xF6, 0xE9),
];

const PAL_GAMEBOY_4: &[Rgb] = &[
    Rgb::new(0x0F, 0x38, 0x0F),
    Rgb::new(0x30, 0x62, 0x30),
    Rgb::new(0x8B, 0xAC, 0x0F),
    Rgb::new(0x9B, 0xBC, 0x0F),
];

const PAL_AERO_4: &[Rgb] = &[
    Rgb::new(0x0A, 0x2E, 0x6E),
    Rgb::new(0x0B, 0x7A, 0xC8),
    Rgb::new(0x5B, 0xD2, 0xA8),
    Rgb::new(0xEE, 0xFA, 0xFF),
];

const PAL_MONO_8: &[Rgb] = &[
    Rgb::new(0x00, 0x00, 0x00),
    Rgb::new(0x24, 0x24, 0x24),
    Rgb::new(0x49, 0x49, 0x49),
    Rgb::new(0x6D, 0x6D, 0x6D),
    Rgb::new(0x92, 0x92, 0x92),
    Rgb::new(0xB6, 0xB6, 0xB6),
    Rgb::new(0xDB, 0xDB, 0xDB),
    Rgb::new(0xFF, 0xFF, 0xFF),
];

pub const PALETTE_PRESETS: &[PalettePreset] = &[
    PalettePreset {
        id: "risograph-3",
        name: "3-Color Risograph",
        colors: PAL_RISO_3,
    },
    PalettePreset {
        id: "gameboy-4",
        name: "4-Tone Game Boy",
        colors: PAL_GAMEBOY_4,
    },
    PalettePreset {
        id: "aero-glass-4",
        name: "4-Tone Aero Glass",
        colors: PAL_AERO_4,
    },
    PalettePreset {
        id: "mono-8",
        name: "8-Tone Monochrome",
        colors: PAL_MONO_8,
    },
];

pub fn find_palette_preset(name: &str) -> Option<PalettePreset> {
    let key = name.trim().to_ascii_lowercase().replace([' ', '_'], "-");
    PALETTE_PRESETS
        .iter()
        .copied()
        .find(|p| p.id == key || p.name.to_ascii_lowercase().replace(' ', "-") == key)
}

/// Active color quantization mode.
#[derive(Clone, Debug, PartialEq)]
pub enum ColorMode {
    /// Strict 2-color mode (exact Ink & exact Paper).
    Duotone { ink: Rgb, paper: Rgb },
    /// 2..=16 luminance-ordered custom palette stops.
    Palette { colors: Vec<Rgb> },
    /// Original RGB per-channel dithering.
    RgbChannels {
        /// Quantization levels per channel (`2..=16`, default `2`).
        levels: u8,
        /// Pre-dither saturation (`0.0..=200.0`, default `100.0`).
        saturation: f32,
    },
}

impl Default for ColorMode {
    fn default() -> Self {
        let p = DUOTONE_PRESETS[0];
        Self::Duotone {
            ink: p.ink,
            paper: p.paper,
        }
    }
}

impl ColorMode {
    /// Paper / background color used for gaps, matte flattening, and odd-dim padding.
    pub fn paper_color(&self) -> Rgb {
        match self {
            Self::Duotone { paper, .. } => *paper,
            Self::Palette { colors } => colors.last().copied().unwrap_or(Rgb::WHITE),
            Self::RgbChannels { .. } => Rgb::WHITE,
        }
    }

    /// Ink / darkest color used for reference.
    pub fn ink_color(&self) -> Rgb {
        match self {
            Self::Duotone { ink, .. } => *ink,
            Self::Palette { colors } => colors.first().copied().unwrap_or(Rgb::BLACK),
            Self::RgbChannels { .. } => Rgb::BLACK,
        }
    }

    /// Returns a sanitized copy with clamped counts and bounds.
    pub fn sanitized(&self) -> Self {
        match self {
            Self::Duotone { ink, paper } => Self::Duotone {
                ink: *ink,
                paper: *paper,
            },
            Self::Palette { colors } => {
                let mut c = colors.clone();
                if c.is_empty() {
                    c.push(DUOTONE_PRESETS[0].ink);
                    c.push(DUOTONE_PRESETS[0].paper);
                } else if c.len() == 1 {
                    c.push(Rgb::WHITE);
                }
                if c.len() > 16 {
                    c.truncate(16);
                }
                Self::Palette { colors: c }
            }
            Self::RgbChannels { levels, saturation } => Self::RgbChannels {
                levels: (*levels).clamp(2, 16),
                saturation: saturation.clamp(0.0, 200.0),
            },
        }
    }
}

/// Algorithm grouping for UI and CLI reporting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlgorithmGroup {
    Ordered,
    ErrorDiffusion,
    SpaceFilling,
}

/// Complete 18-algorithm dithering suite.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Algorithm {
    // Group 1: Ordered / Point-Wise (100% temporally stable)
    #[default]
    Bayer,
    HalftoneClustered,
    BlueNoise,
    Ign,
    WhiteNoise,
    Threshold,
    // Group 2: Error Diffusion
    FloydSteinberg,
    FalseFloydSteinberg,
    Atkinson,
    JarvisJudiceNinke,
    Stucki,
    Burkes,
    Sierra3,
    Sierra2,
    SierraLite,
    ShiauFan,
    StevensonArce,
    // Group 3: Space-Filling Curve
    Riemersma,
}

impl Algorithm {
    pub const ALL: &'static [Self] = &[
        Self::Bayer,
        Self::HalftoneClustered,
        Self::BlueNoise,
        Self::Ign,
        Self::WhiteNoise,
        Self::Threshold,
        Self::FloydSteinberg,
        Self::FalseFloydSteinberg,
        Self::Atkinson,
        Self::JarvisJudiceNinke,
        Self::Stucki,
        Self::Burkes,
        Self::Sierra3,
        Self::Sierra2,
        Self::SierraLite,
        Self::ShiauFan,
        Self::StevensonArce,
        Self::Riemersma,
    ];

    pub const fn slug(self) -> &'static str {
        match self {
            Self::Bayer => "bayer",
            Self::HalftoneClustered => "halftone",
            Self::BlueNoise => "blue-noise",
            Self::Ign => "ign",
            Self::WhiteNoise => "white-noise",
            Self::Threshold => "threshold",
            Self::FloydSteinberg => "floyd-steinberg",
            Self::FalseFloydSteinberg => "false-floyd-steinberg",
            Self::Atkinson => "atkinson",
            Self::JarvisJudiceNinke => "jarvis-judice-ninke",
            Self::Stucki => "stucki",
            Self::Burkes => "burkes",
            Self::Sierra3 => "sierra3",
            Self::Sierra2 => "sierra2",
            Self::SierraLite => "sierra-lite",
            Self::ShiauFan => "shiau-fan",
            Self::StevensonArce => "stevenson-arce",
            Self::Riemersma => "riemersma",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Bayer => "Bayer Ordered",
            Self::HalftoneClustered => "Halftone Clustered",
            Self::BlueNoise => "Blue Noise (64×64)",
            Self::Ign => "Interleaved Grad. Noise",
            Self::WhiteNoise => "White Noise",
            Self::Threshold => "Hard Threshold",
            Self::FloydSteinberg => "Floyd–Steinberg",
            Self::FalseFloydSteinberg => "False Floyd–Steinberg",
            Self::Atkinson => "Atkinson",
            Self::JarvisJudiceNinke => "Jarvis–Judice–Ninke",
            Self::Stucki => "Stucki",
            Self::Burkes => "Burkes",
            Self::Sierra3 => "Sierra-3 (Full)",
            Self::Sierra2 => "Two-Row Sierra",
            Self::SierraLite => "Sierra Lite",
            Self::ShiauFan => "Shiau–Fan",
            Self::StevensonArce => "Stevenson–Arce",
            Self::Riemersma => "Riemersma (Hilbert)",
        }
    }

    pub const fn group(self) -> AlgorithmGroup {
        match self {
            Self::Bayer
            | Self::HalftoneClustered
            | Self::BlueNoise
            | Self::Ign
            | Self::WhiteNoise
            | Self::Threshold => AlgorithmGroup::Ordered,
            Self::FloydSteinberg
            | Self::FalseFloydSteinberg
            | Self::Atkinson
            | Self::JarvisJudiceNinke
            | Self::Stucki
            | Self::Burkes
            | Self::Sierra3
            | Self::Sierra2
            | Self::SierraLite
            | Self::ShiauFan
            | Self::StevensonArce => AlgorithmGroup::ErrorDiffusion,
            Self::Riemersma => AlgorithmGroup::SpaceFilling,
        }
    }

    pub const fn is_error_diffusion(self) -> bool {
        matches!(self.group(), AlgorithmGroup::ErrorDiffusion)
    }

    pub const fn is_video_stable(self) -> bool {
        matches!(self.group(), AlgorithmGroup::Ordered)
    }

    pub fn parse(input: &str) -> Option<Self> {
        let key = input.trim().to_ascii_lowercase().replace([' ', '_'], "-");
        match key.as_str() {
            "bayer" | "bayer-ordered" | "bayer-8x8" | "ordered" => Some(Self::Bayer),
            "halftone" | "halftone-clustered" | "clustered" | "dot" => {
                Some(Self::HalftoneClustered)
            }
            "blue-noise" | "bluenoise" | "vac" | "void-and-cluster" => Some(Self::BlueNoise),
            "ign" | "interleaved-gradient-noise" | "jimenez" => Some(Self::Ign),
            "white-noise" | "whitenoise" | "noise" | "hash" => Some(Self::WhiteNoise),
            "threshold" | "hard-threshold" | "stencil" => Some(Self::Threshold),
            "floyd-steinberg" | "floyd" | "fs" => Some(Self::FloydSteinberg),
            "false-floyd-steinberg" | "false-floyd" | "ffs" => Some(Self::FalseFloydSteinberg),
            "atkinson" | "atk" => Some(Self::Atkinson),
            "jarvis-judice-ninke" | "jjn" | "jarvis" => Some(Self::JarvisJudiceNinke),
            "stucki" => Some(Self::Stucki),
            "burkes" => Some(Self::Burkes),
            "sierra3" | "sierra-3" | "sierra" | "sierra-full" => Some(Self::Sierra3),
            "sierra2" | "sierra-2" | "two-row-sierra" | "sierra-two-row" => Some(Self::Sierra2),
            "sierra-lite" | "sierralite" | "sierra-1" => Some(Self::SierraLite),
            "shiau-fan" | "shiaufan" | "sf" => Some(Self::ShiauFan),
            "stevenson-arce" | "stevenson" | "sa" => Some(Self::StevensonArce),
            "riemersma" | "hilbert" => Some(Self::Riemersma),
            _ => None,
        }
    }
}

/// Supported Bayer matrix dimensions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BayerSize {
    B2 = 2,
    B4 = 4,
    #[default]
    B8 = 8,
    B16 = 16,
}

impl BayerSize {
    pub const fn dim(self) -> usize {
        self as usize
    }

    pub fn from_u32(v: u32) -> Option<Self> {
        match v {
            2 => Some(Self::B2),
            4 => Some(Self::B4),
            8 => Some(Self::B8),
            16 => Some(Self::B16),
            _ => None,
        }
    }
}

/// Supported Halftone Clustered Dot screen dimensions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum HalftoneSize {
    H4 = 4,
    #[default]
    H8 = 8,
}

impl HalftoneSize {
    pub const fn dim(self) -> usize {
        self as usize
    }

    pub fn from_u32(v: u32) -> Option<Self> {
        match v {
            4 => Some(Self::H4),
            8 => Some(Self::H8),
            _ => None,
        }
    }
}

/// Dual grid sizing mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridMode {
    /// Macro pixel block size in input pixels (`1..=64`).
    PixelSize(u32),
    /// Exact horizontal count of dither pixels (`16..=4096`).
    TargetWidth(u32),
}

impl Default for GridMode {
    fn default() -> Self {
        Self::PixelSize(1)
    }
}

impl GridMode {
    /// Resolves `(grid_w, grid_h)` preserving aspect ratio for input `(in_w, in_h)`.
    pub fn resolve(self, in_w: u32, in_h: u32) -> (u32, u32) {
        let w = in_w.max(1);
        let h = in_h.max(1);
        match self {
            Self::PixelSize(px) => {
                let s = px.clamp(1, 64);
                let gw = (w / s).max(1);
                let gh = (h / s).max(1);
                (gw, gh)
            }
            Self::TargetWidth(target) => {
                let gw = target.clamp(16, 4096).min(w.max(1));
                let gw = gw.max(1);
                let aspect = h as f64 / w as f64;
                let gh = (gw as f64 * aspect).round().max(1.0) as u32;
                (gw, gh)
            }
        }
    }
}

/// Pixel dot geometry when rasterizing macro pixels to output resolution.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PixelShape {
    #[default]
    Square,
    Round,
    Diamond,
}

impl PixelShape {
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Square => "square",
            Self::Round => "round",
            Self::Diamond => "diamond",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Square => "Square",
            Self::Round => "Round Dot",
            Self::Diamond => "Diamond",
        }
    }

    pub fn parse(input: &str) -> Option<Self> {
        match input.trim().to_ascii_lowercase().as_str() {
            "square" | "sq" | "rect" => Some(Self::Square),
            "round" | "dot" | "circle" | "led" => Some(Self::Round),
            "diamond" | "rhombus" => Some(Self::Diamond),
            _ => None,
        }
    }
}

/// Output resolution mode.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum OutputSizing {
    /// Exact input dimensions.
    #[default]
    Native,
    /// Scale multiplier (`0.5`, `1.0`, `2.0`, `4.0`, etc.).
    Scale(f32),
    /// Aspect-locked output targeting an explicit width.
    FitWidth(u32),
    /// Aspect-locked output targeting an explicit height.
    FitHeight(u32),
    /// Explicit target `(width, height)` in pixels.
    Custom(u32, u32),
}

impl OutputSizing {
    pub fn resolve(self, in_w: u32, in_h: u32) -> (u32, u32) {
        let w = in_w.max(1);
        let h = in_h.max(1);
        match self {
            Self::Native => (w, h),
            Self::Scale(mult) => {
                let m = mult.clamp(0.1, 8.0);
                let ow = ((w as f32 * m).round() as u32).max(1);
                let oh = ((h as f32 * m).round() as u32).max(1);
                (ow, oh)
            }
            Self::FitWidth(tw) => {
                let ow = tw.clamp(1, 16_384);
                let oh = ((ow as f64 * (h as f64 / w as f64)).round() as u32).clamp(1, 16_384);
                (ow, oh)
            }
            Self::FitHeight(th) => {
                let oh = th.clamp(1, 16_384);
                let ow = ((oh as f64 * (w as f64 / h as f64)).round() as u32).clamp(1, 16_384);
                (ow, oh)
            }
            Self::Custom(cw, ch) => (cw.clamp(1, 16_384), ch.clamp(1, 16_384)),
        }
    }
}

/// Handling of alpha transparency in input images.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AlphaMode {
    /// Composite input alpha over the active Paper color.
    #[default]
    FlattenToPaper,
    /// Preserve alpha channel (outputs 32-bit RGBA PNG).
    PreserveAlpha,
}

/// Video export quality / container tiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum VideoQuality {
    /// `libx264rgb -crf 0 -preset medium -pix_fmt rgb24` (`.mkv`)
    #[default]
    Lossless,
    /// `ffv1 -level 3 -pix_fmt gbrp` (`.mkv`)
    Archive,
    /// `libx264 -crf 12 -pix_fmt yuv444p` Rec.709 (`.mkv`)
    High444,
    /// `libx264 -crf 14 -pix_fmt yuv420p` Rec.709 + even-dim pad (`.mp4`)
    Compat,
    /// Lossless animated GIF89a with optional FPS cap.
    Gif { fps: Option<u32> },
}

impl VideoQuality {
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Lossless => "lossless",
            Self::Archive => "archive",
            Self::High444 => "high444",
            Self::Compat => "compat",
            Self::Gif { .. } => "gif",
        }
    }

    pub const fn extension(self) -> &'static str {
        match self {
            Self::Lossless | Self::Archive | Self::High444 => "mkv",
            Self::Compat => "mp4",
            Self::Gif { .. } => "gif",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Lossless => "Lossless x264rgb (.mkv)",
            Self::Archive => "Archive FFV1 (.mkv)",
            Self::High444 => "High 4:4:4 (.mkv)",
            Self::Compat => "Compat MP4 (yuv420p)",
            Self::Gif { .. } => "Animated GIF (.gif)",
        }
    }

    pub fn parse(input: &str, gif_fps: Option<u32>) -> Option<Self> {
        match input.trim().to_ascii_lowercase().as_str() {
            "lossless" | "x264rgb" | "mkv" => Some(Self::Lossless),
            "archive" | "ffv1" => Some(Self::Archive),
            "high444" | "444" | "yuv444p" => Some(Self::High444),
            "compat" | "mp4" | "h264" | "yuv420p" => Some(Self::Compat),
            "gif" => Some(Self::Gif { fps: gif_fps }),
            _ => None,
        }
    }
}

/// Output format selection for CLI/GUI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum OutputFormat {
    /// Lossless PNG for images, GIF89a for GIFs, container matching quality for video.
    #[default]
    Auto,
    /// Match input extension, redirecting lossy `.jpg`/`.jpeg` to lossless `.png`.
    Match,
    /// Force PNG output (single frame for GIFs/images).
    Png,
    /// Force GIF89a output.
    Gif,
}

impl OutputFormat {
    pub fn parse(input: &str) -> Option<Self> {
        match input.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "match" => Some(Self::Match),
            "png" => Some(Self::Png),
            "gif" => Some(Self::Gif),
            _ => None,
        }
    }
}

/// Complete deterministic photo pre-processing settings.
#[derive(Clone, Debug, PartialEq)]
pub struct PhotoAdjustments {
    /// Exposure in EV (`-3.0..=+3.0`).
    pub exposure: f32,
    /// Brightness (`-100.0..=+100.0`).
    pub brightness: f32,
    /// Contrast (`-100.0..=+100.0`).
    pub contrast: f32,
    /// Gamma (`0.10..=5.00`).
    pub gamma: f32,
    /// Highlight shoulder control (`-100.0..=+100.0`).
    pub highlights: f32,
    /// Shadow lift/crush control (`-100.0..=+100.0`).
    pub shadows: f32,
    /// Black point / low cut percentage (`0.0..=95.0`).
    pub black_point: f32,
    /// White point / high cut percentage (`5.0..=100.0`).
    pub white_point: f32,
    /// Threshold bias (`-100.0..=+100.0`).
    pub bias: f32,
    /// Pre-blur / denoise strength (`0.0..=100.0`).
    pub blur: f32,
    /// 3×3 unsharp mask detail sharpen strength (`0.0..=100.0`).
    pub sharpen: f32,
    /// Optional R/G/B channel mixer weights (`-100.0..=+200.0`).
    pub channel_mix: [f32; 3],
    /// Whether custom channel mixer weights override default Rec. 709.
    pub use_channel_mix: bool,
    /// Process luminance & tone curve in linear light via IEC 61966-2-1 LUTs.
    pub linear_light: bool,
    /// Invert tones before dithering.
    pub invert: bool,
}

impl Default for PhotoAdjustments {
    fn default() -> Self {
        Self {
            exposure: 0.0,
            brightness: 0.0,
            contrast: 0.0,
            gamma: 1.0,
            highlights: 0.0,
            shadows: 0.0,
            black_point: 0.0,
            white_point: 100.0,
            bias: 0.0,
            blur: 0.0,
            sharpen: 0.0,
            channel_mix: [21.26, 71.52, 7.22],
            use_channel_mix: false,
            linear_light: false,
            invert: false,
        }
    }
}

impl PhotoAdjustments {
    /// Returns a clamped copy where `black_point < white_point` is guaranteed.
    pub fn sanitized(&self) -> Self {
        let bp = self.black_point.clamp(0.0, 95.0);
        let wp = self.white_point.clamp(5.0, 100.0).max(bp + 1.0).min(100.0);
        let bp = bp.min(wp - 1.0).max(0.0);
        Self {
            exposure: self.exposure.clamp(-3.0, 3.0),
            brightness: self.brightness.clamp(-100.0, 100.0),
            contrast: self.contrast.clamp(-100.0, 100.0),
            gamma: self.gamma.clamp(0.10, 5.0),
            highlights: self.highlights.clamp(-100.0, 100.0),
            shadows: self.shadows.clamp(-100.0, 100.0),
            black_point: bp,
            white_point: wp,
            bias: self.bias.clamp(-100.0, 100.0),
            blur: self.blur.clamp(0.0, 100.0),
            sharpen: self.sharpen.clamp(0.0, 100.0),
            channel_mix: [
                self.channel_mix[0].clamp(-100.0, 200.0),
                self.channel_mix[1].clamp(-100.0, 200.0),
                self.channel_mix[2].clamp(-100.0, 200.0),
            ],
            use_channel_mix: self.use_channel_mix,
            linear_light: self.linear_light,
            invert: self.invert,
        }
    }

    pub fn is_identity(&self) -> bool {
        self.exposure.abs() < 1e-4
            && self.brightness.abs() < 1e-4
            && self.contrast.abs() < 1e-4
            && (self.gamma - 1.0).abs() < 1e-4
            && self.highlights.abs() < 1e-4
            && self.shadows.abs() < 1e-4
            && self.black_point.abs() < 1e-4
            && (self.white_point - 100.0).abs() < 1e-4
            && self.bias.abs() < 1e-4
            && !self.invert
    }
}

/// Complete configuration for Duotone Studio rendering.
#[derive(Clone, Debug, PartialEq)]
pub struct DitherConfig {
    pub color_mode: ColorMode,
    pub algorithm: Algorithm,
    pub bayer_size: BayerSize,
    pub halftone_size: HalftoneSize,
    pub serpentine: bool,
    /// Universal dither strength (`0.0..=200.0`, default `100.0`).
    pub strength: f32,
    /// Spatial white-noise seed.
    pub seed: u64,
    /// Per-frame animated film-grain seed toggle for White Noise.
    pub animate_noise: bool,
    pub grid_mode: GridMode,
    pub pixel_shape: PixelShape,
    /// Spacing between dots as percentage of macro cell (`0.0..=50.0`).
    pub pixel_gap: f32,
    pub output_sizing: OutputSizing,
    pub alpha_mode: AlphaMode,
    pub photo: PhotoAdjustments,
    pub video_quality: VideoQuality,
    pub output_format: OutputFormat,
}

impl Default for DitherConfig {
    fn default() -> Self {
        Self {
            color_mode: ColorMode::default(),
            algorithm: Algorithm::Bayer,
            bayer_size: BayerSize::B8,
            halftone_size: HalftoneSize::H8,
            serpentine: true,
            strength: 100.0,
            seed: 42,
            animate_noise: false,
            grid_mode: GridMode::PixelSize(1),
            pixel_shape: PixelShape::Square,
            pixel_gap: 0.0,
            output_sizing: OutputSizing::Native,
            alpha_mode: AlphaMode::FlattenToPaper,
            photo: PhotoAdjustments::default(),
            video_quality: VideoQuality::Lossless,
            output_format: OutputFormat::Auto,
        }
    }
}

impl DitherConfig {
    /// Smart resolution-aware recommended macro pixel scale.
    pub const fn recommended_scale(width: u32, height: u32) -> u32 {
        let max_dim = if width > height { width } else { height };
        if max_dim <= 700 {
            1
        } else if max_dim < 1600 {
            2
        } else if max_dim < 2600 {
            3
        } else {
            4
        }
    }

    /// Returns the best recommended defaults for a loaded media dimension.
    pub fn recommended_for(width: u32, height: u32) -> Self {
        Self {
            grid_mode: GridMode::PixelSize(Self::recommended_scale(width, height)),
            ..Self::default()
        }
    }

    /// Returns a validated, clamped configuration.
    pub fn sanitized(&self) -> Self {
        let grid_mode = match self.grid_mode {
            GridMode::PixelSize(s) => GridMode::PixelSize(s.clamp(1, 64)),
            GridMode::TargetWidth(tw) => GridMode::TargetWidth(tw.clamp(16, 4096)),
        };
        Self {
            color_mode: self.color_mode.sanitized(),
            algorithm: self.algorithm,
            bayer_size: self.bayer_size,
            halftone_size: self.halftone_size,
            serpentine: self.serpentine,
            strength: self.strength.clamp(0.0, 200.0),
            seed: self.seed,
            animate_noise: self.animate_noise,
            grid_mode,
            pixel_shape: self.pixel_shape,
            pixel_gap: self.pixel_gap.clamp(0.0, 50.0),
            output_sizing: self.output_sizing,
            alpha_mode: self.alpha_mode,
            photo: self.photo.sanitized(),
            video_quality: self.video_quality,
            output_format: self.output_format,
        }
    }
}

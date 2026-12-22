use std::fmt;
use std::sync::OnceLock;

/// Exact 8-bit sRGB triplet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const BLACK: Self = Self { r: 0, g: 0, b: 0 };
    pub const WHITE: Self = Self {
        r: 255,
        g: 255,
        b: 255,
    };

    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Parses `#RRGGBB`, `RRGGBB`, `#RGB`, or `RGB`.
    pub fn parse_hex(input: &str) -> Result<Self, String> {
        let s = input.trim().trim_start_matches('#');
        match s.len() {
            6 => {
                let r = u8::from_str_radix(&s[0..2], 16)
                    .map_err(|_| format!("Invalid hex color: {input}"))?;
                let g = u8::from_str_radix(&s[2..4], 16)
                    .map_err(|_| format!("Invalid hex color: {input}"))?;
                let b = u8::from_str_radix(&s[4..6], 16)
                    .map_err(|_| format!("Invalid hex color: {input}"))?;
                Ok(Self { r, g, b })
            }
            3 => {
                let r = u8::from_str_radix(&s[0..1], 16)
                    .map_err(|_| format!("Invalid hex color: {input}"))?;
                let g = u8::from_str_radix(&s[1..2], 16)
                    .map_err(|_| format!("Invalid hex color: {input}"))?;
                let b = u8::from_str_radix(&s[2..3], 16)
                    .map_err(|_| format!("Invalid hex color: {input}"))?;
                Ok(Self {
                    r: r * 17,
                    g: g * 17,
                    b: b * 17,
                })
            }
            _ => Err(format!(
                "Invalid hex color '{input}' (expected #RRGGBB or #RGB)"
            )),
        }
    }

    /// Returns `#RRGGBB` uppercase.
    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    /// Returns `RRGGBB` uppercase without leading `#`.
    pub fn to_hex_bare(self) -> String {
        format!("{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    /// Returns Win32 COLORREF (`0x00BBGGRR`).
    pub const fn to_colorref(self) -> u32 {
        (self.r as u32) | ((self.g as u32) << 8) | ((self.b as u32) << 16)
    }

    /// Constructs from Win32 COLORREF (`0x00BBGGRR`).
    pub const fn from_colorref(cref: u32) -> Self {
        Self {
            r: (cref & 0xFF) as u8,
            g: ((cref >> 8) & 0xFF) as u8,
            b: ((cref >> 16) & 0xFF) as u8,
        }
    }

    /// Rec. 709 perceived luminance in `[0.0, 1.0]` using sRGB values.
    #[inline]
    pub fn luma_srgb(self) -> f32 {
        (0.2126 * self.r as f32 + 0.7152 * self.g as f32 + 0.0722 * self.b as f32) / 255.0
    }

    /// Rec. 709 luminance in linear light `[0.0, 1.0]`.
    #[inline]
    pub fn luma_linear(self) -> f32 {
        let lut = srgb_to_linear_lut();
        0.2126 * lut[self.r as usize]
            + 0.7152 * lut[self.g as usize]
            + 0.0722 * lut[self.b as usize]
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

/// Exact 8-bit sRGBA pixel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn from_rgb(c: Rgb, a: u8) -> Self {
        Self {
            r: c.r,
            g: c.g,
            b: c.b,
            a,
        }
    }

    pub const fn to_rgb(self) -> Rgb {
        Rgb {
            r: self.r,
            g: self.g,
            b: self.b,
        }
    }
}

/// Returns a 256-entry IEC 61966-2-1 sRGB -> linear-light lookup table.
pub fn srgb_to_linear_lut() -> &'static [f32; 256] {
    static LUT: OnceLock<[f32; 256]> = OnceLock::new();
    LUT.get_or_init(|| {
        let mut table = [0.0f32; 256];
        for (i, slot) in table.iter_mut().enumerate() {
            let s = i as f32 / 255.0;
            *slot = if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            };
        }
        table
    })
}

/// Converts a single sRGB channel `[0.0, 1.0]` to linear light `[0.0, 1.0]`.
#[inline]
pub fn srgb_to_linear(s: f32) -> f32 {
    let s = s.clamp(0.0, 1.0);
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

/// Converts a single linear-light channel `[0.0, 1.0]` to sRGB `[0.0, 1.0]`.
#[inline]
pub fn linear_to_srgb(l: f32) -> f32 {
    let l = l.clamp(0.0, 1.0);
    if l <= 0.003_130_8 {
        l * 12.92
    } else {
        1.055 * l.powf(1.0 / 2.4) - 0.055
    }
}

/// Normalizes RGB channel mixer weights (`-100..=+200`) safely.
/// Falls back to Rec. 709 weights if the sum is near zero.
#[inline]
pub fn normalize_channel_mix(mix_pct: [f32; 3]) -> [f32; 3] {
    let r = mix_pct[0].clamp(-100.0, 200.0);
    let g = mix_pct[1].clamp(-100.0, 200.0);
    let b = mix_pct[2].clamp(-100.0, 200.0);
    let sum = r + g + b;
    if sum.abs() < 1e-3 {
        [0.2126, 0.7152, 0.0722]
    } else {
        // Use abs(sum) so negative-dominant mixes don't invert channel polarity.
        let inv = 1.0 / sum.abs();
        [r * inv, g * inv, b * inv]
    }
}

/// Computes normalized luminance from `[0.0, 1.0]` RGB triplet using given weights.
#[inline]
pub fn compute_luma(r: f32, g: f32, b: f32, weights: [f32; 3]) -> f32 {
    (r * weights[0] + g * weights[1] + b * weights[2]).clamp(0.0, 1.0)
}

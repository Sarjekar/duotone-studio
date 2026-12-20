//! Frutiger Aero themes: **Crystal Sky** (default light) & **Dark Aero Midnight**.

use duotone_core::color::Rgb;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum ThemeKind {
    #[default]
    CrystalSky,
    DarkAero,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct RgbaF {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl RgbaF {
    pub(crate) const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }
    pub(crate) const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct AeroTheme {
    pub kind: ThemeKind,
    pub sky_top: Rgb,
    pub sky_mid: Rgb,
    pub sky_bottom: Rgb,
    pub bokeh_a: RgbaF,
    pub bokeh_b: RgbaF,
    pub bokeh_c: RgbaF,
    pub canvas_surround: Rgb,
    pub canvas_border: RgbaF,
    pub glass_fill: RgbaF,
    pub glass_fill_strong: RgbaF,
    pub glass_border: RgbaF,
    pub glass_rim: RgbaF,
    pub shadow_color: RgbaF,
    pub text_primary: Rgb,
    pub text_secondary: Rgb,
    pub text_on_accent: Rgb,
    pub dwm_border: Rgb,
    pub aqua_top: Rgb,
    pub aqua_bottom: Rgb,
    pub aqua_border: RgbaF,
    pub emerald_top: Rgb,
    pub emerald_bottom: Rgb,
    pub emerald_border: RgbaF,
    pub neutral_top: Rgb,
    pub neutral_bottom: Rgb,
    pub neutral_border: RgbaF,
    pub trough_fill: RgbaF,
    pub trough_border: RgbaF,
    pub pill_track: RgbaF,
    pub badge_fill: RgbaF,
    pub badge_text: Rgb,
}

impl AeroTheme {
    pub(crate) const fn crystal_sky() -> Self {
        Self {
            kind: ThemeKind::CrystalSky,
            sky_top: Rgb::new(0xE8, 0xF6, 0xFF),
            sky_mid: Rgb::new(0xC6, 0xE8, 0xFA),
            sky_bottom: Rgb::new(0xDC, 0xF8, 0xF0),
            bokeh_a: RgbaF::new(0x70, 0xD6, 0xFF, 82),
            bokeh_b: RgbaF::new(0x7E, 0xF2, 0xBA, 72),
            bokeh_c: RgbaF::new(0xFF, 0xFF, 0xFF, 118),
            // Clean neutral frosted surround so UI never biases artwork color perception.
            canvas_surround: Rgb::new(0xEE, 0xF4, 0xF8),
            canvas_border: RgbaF::new(0x9C, 0xCA, 0xE2, 200),
            glass_fill: RgbaF::new(255, 255, 255, 196),
            glass_fill_strong: RgbaF::new(255, 255, 255, 224),
            glass_border: RgbaF::new(0x88, 0xC6, 0xE6, 225),
            glass_rim: RgbaF::new(255, 255, 255, 240),
            shadow_color: RgbaF::new(0x0D, 0x3A, 0x63, 34),
            text_primary: Rgb::new(0x0D, 0x29, 0x45),
            text_secondary: Rgb::new(0x37, 0x5E, 0x82),
            text_on_accent: Rgb::new(0xFF, 0xFF, 0xFF),
            dwm_border: Rgb::new(0x78, 0xC8, 0xF0),
            aqua_top: Rgb::new(0x3E, 0xC5, 0xFF),
            aqua_bottom: Rgb::new(0x0A, 0x7E, 0xE6),
            aqua_border: RgbaF::new(0x08, 0x5C, 0xB8, 220),
            emerald_top: Rgb::new(0x5B, 0xE8, 0x78),
            emerald_bottom: Rgb::new(0x16, 0xA3, 0x4A),
            emerald_border: RgbaF::new(0x0F, 0x7A, 0x37, 220),
            neutral_top: Rgb::new(0xFB, 0xFD, 0xFF),
            neutral_bottom: Rgb::new(0xDF, 0xEE, 0xF8),
            neutral_border: RgbaF::new(0x86, 0xB8, 0xD6, 210),
            trough_fill: RgbaF::new(0xB9, 0xD6, 0xE8, 175),
            trough_border: RgbaF::new(0x7B, 0xB0, 0xCE, 200),
            pill_track: RgbaF::new(0xD2, 0xE8, 0xF6, 185),
            badge_fill: RgbaF::new(0xD2, 0xEE, 0xFC, 215),
            badge_text: Rgb::new(0x0A, 0x4E, 0x8C),
        }
    }

    pub(crate) const fn dark_aero() -> Self {
        Self {
            kind: ThemeKind::DarkAero,
            sky_top: Rgb::new(0x0B, 0x1B, 0x2F),
            sky_mid: Rgb::new(0x0F, 0x29, 0x42),
            sky_bottom: Rgb::new(0x0A, 0x2C, 0x30),
            bokeh_a: RgbaF::new(0x1D, 0x9B, 0xF0, 56),
            bokeh_b: RgbaF::new(0x28, 0xD1, 0x92, 42),
            bokeh_c: RgbaF::new(0x78, 0xCE, 0xFF, 38),
            canvas_surround: Rgb::new(0x19, 0x22, 0x2C),
            canvas_border: RgbaF::new(0x42, 0x7A, 0xA4, 175),
            glass_fill: RgbaF::new(0x16, 0x2E, 0x47, 198),
            glass_fill_strong: RgbaF::new(0x1B, 0x37, 0x54, 224),
            glass_border: RgbaF::new(0x52, 0xA4, 0xD8, 155),
            glass_rim: RgbaF::new(0xA6, 0xDE, 0xFF, 118),
            shadow_color: RgbaF::new(0x00, 0x06, 0x12, 98),
            text_primary: Rgb::new(0xEA, 0xF6, 0xFF),
            text_secondary: Rgb::new(0x9C, 0xC4, 0xE2),
            text_on_accent: Rgb::new(0xFF, 0xFF, 0xFF),
            dwm_border: Rgb::new(0x2A, 0x6F, 0xA4),
            aqua_top: Rgb::new(0x32, 0xB8, 0xFF),
            aqua_bottom: Rgb::new(0x07, 0x68, 0xC8),
            aqua_border: RgbaF::new(0x6C, 0xCC, 0xFF, 190),
            emerald_top: Rgb::new(0x44, 0xDF, 0x72),
            emerald_bottom: Rgb::new(0x11, 0x8A, 0x3E),
            emerald_border: RgbaF::new(0x7D, 0xF2, 0xA0, 180),
            neutral_top: Rgb::new(0x24, 0x44, 0x66),
            neutral_bottom: Rgb::new(0x17, 0x2F, 0x4A),
            neutral_border: RgbaF::new(0x56, 0x9C, 0xCC, 165),
            trough_fill: RgbaF::new(0x0C, 0x1B, 0x2C, 210),
            trough_border: RgbaF::new(0x45, 0x88, 0xB8, 170),
            pill_track: RgbaF::new(0x10, 0x24, 0x3A, 200),
            badge_fill: RgbaF::new(0x1A, 0x42, 0x68, 220),
            badge_text: Rgb::new(0x99, 0xDC, 0xFF),
        }
    }

    pub(crate) const fn for_kind(kind: ThemeKind) -> Self {
        match kind {
            ThemeKind::CrystalSky => Self::crystal_sky(),
            ThemeKind::DarkAero => Self::dark_aero(),
        }
    }
}

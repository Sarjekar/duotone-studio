//! Pure-Rust anti-aliased SDF Frutiger Aero glass & Aqua shader renderer
//! targeting a 32-bit BGRA premultiplied DIBSection.

use crate::theme::{AeroTheme, RgbaF};
use duotone_core::color::Rgb;

#[derive(Clone, Copy, Debug)]
pub(crate) enum ButtonStyle {
    Neutral,
    Aqua,
    Emerald,
}

/// Software BGRA canvas wrapping a DIBSection pixel slice.
pub(crate) struct AeroCanvas<'a> {
    pub buf: &'a mut [u8],
    pub w: i32,
    pub h: i32,
    pub clip: (i32, i32, i32, i32), // (x0, y0, x1, y1)
}

impl<'a> AeroCanvas<'a> {
    pub(crate) fn new(buf: &'a mut [u8], w: i32, h: i32) -> Self {
        Self {
            buf,
            w,
            h,
            clip: (0, 0, w, h),
        }
    }

    pub(crate) fn with_clip<F: FnOnce(&mut Self)>(&mut self, x: i32, y: i32, w: i32, h: i32, f: F) {
        let prev = self.clip;
        self.clip = (
            prev.0.max(x),
            prev.1.max(y),
            prev.2.min(x + w),
            prev.3.min(y + h),
        );
        if self.clip.2 > self.clip.0 && self.clip.3 > self.clip.1 {
            f(self);
        }
        self.clip = prev;
    }

    #[inline]
    fn blend_px(&mut self, x: i32, y: i32, r: u8, g: u8, b: u8, a: f32) {
        if a <= 0.002 || x < self.clip.0 || y < self.clip.1 || x >= self.clip.2 || y >= self.clip.3
        {
            return;
        }
        let a = a.clamp(0.0, 1.0);
        let ia = 1.0 - a;
        let p = ((y as usize) * (self.w as usize) + (x as usize)) * 4;
        let db = self.buf[p] as f32;
        let dg = self.buf[p + 1] as f32;
        let dr = self.buf[p + 2] as f32;
        self.buf[p] = (b as f32 * a + db * ia).round().clamp(0.0, 255.0) as u8;
        self.buf[p + 1] = (g as f32 * a + dg * ia).round().clamp(0.0, 255.0) as u8;
        self.buf[p + 2] = (r as f32 * a + dr * ia).round().clamp(0.0, 255.0) as u8;
        self.buf[p + 3] = 255;
    }

    /// Renders the luminous Frutiger Aero sky-aqua-mint backdrop with soft aurora bokeh blooms.
    pub(crate) fn draw_aurora_backdrop(&mut self, t: &AeroTheme) {
        let fw = self.w.max(1) as f32;
        let fh = self.h.max(1) as f32;

        // Bokeh bloom centers (normalized coordinates).
        let orbs = [
            (0.14 * fw, 0.16 * fh, 0.34 * fh.max(fw * 0.4), t.bokeh_a),
            (0.84 * fw, 0.82 * fh, 0.42 * fh.max(fw * 0.4), t.bokeh_b),
            (0.56 * fw, 0.08 * fh, 0.28 * fh.max(fw * 0.35), t.bokeh_c),
            (0.28 * fw, 0.88 * fh, 0.24 * fh.max(fw * 0.3), t.bokeh_c),
        ];

        for y in 0..self.h {
            let ty = y as f32 / fh;
            let row = (y as usize) * (self.w as usize) * 4;
            for x in 0..self.w {
                let tx = x as f32 / fw;
                let diag = (ty * 0.72 + tx * 0.28).clamp(0.0, 1.0);
                let (mut r, mut g, mut b) = if diag < 0.5 {
                    let k = diag * 2.0;
                    (
                        lerp(t.sky_top.r, t.sky_mid.r, k),
                        lerp(t.sky_top.g, t.sky_mid.g, k),
                        lerp(t.sky_top.b, t.sky_mid.b, k),
                    )
                } else {
                    let k = (diag - 0.5) * 2.0;
                    (
                        lerp(t.sky_mid.r, t.sky_bottom.r, k),
                        lerp(t.sky_mid.g, t.sky_bottom.g, k),
                        lerp(t.sky_mid.b, t.sky_bottom.b, k),
                    )
                };

                // Soft aurora bokeh blooms.
                let fx = x as f32;
                let fy = y as f32;
                for &(cx, cy, rad, col) in &orbs {
                    let dx = fx - cx;
                    let dy = fy - cy;
                    let d2 = dx * dx + dy * dy;
                    let r2 = rad * rad;
                    if d2 < r2 {
                        let fall = 1.0 - (d2 / r2);
                        let a = fall * fall * (col.a as f32 / 255.0);
                        let ia = 1.0 - a;
                        r = col.r as f32 * a + r * ia;
                        g = col.g as f32 * a + g * ia;
                        b = col.b as f32 * a + b * ia;
                    }
                }

                let p = row + (x as usize) * 4;
                self.buf[p] = b.round().clamp(0.0, 255.0) as u8;
                self.buf[p + 1] = g.round().clamp(0.0, 255.0) as u8;
                self.buf[p + 2] = r.round().clamp(0.0, 255.0) as u8;
                self.buf[p + 3] = 255;
            }
        }
    }

    /// Draws an anti-aliased rounded rectangle with solid RGBA fill and optional border.
    pub(crate) fn draw_rounded_rect(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius: f32,
        fill: RgbaF,
        border: Option<RgbaF>,
        border_w: f32,
    ) {
        if w <= 0 || h <= 0 {
            return;
        }
        let rad = radius.min(w as f32 * 0.5).min(h as f32 * 0.5);
        let cx = x as f32 + w as f32 * 0.5;
        let cy = y as f32 + h as f32 * 0.5;
        let hw = w as f32 * 0.5;
        let hh = h as f32 * 0.5;

        let x0 = (x - 1).max(self.clip.0);
        let y0 = (y - 1).max(self.clip.1);
        let x1 = (x + w + 1).min(self.clip.2);
        let y1 = (y + h + 1).min(self.clip.3);

        for py in y0..y1 {
            let fy = py as f32 + 0.5 - cy;
            for px in x0..x1 {
                let fx = px as f32 + 0.5 - cx;
                let sd = sd_rounded_box(fx, fy, hw, hh, rad);
                let fill_cov = (0.5 - sd).clamp(0.0, 1.0);
                if fill_cov <= 0.0 {
                    continue;
                }
                if let Some(bc) = border {
                    let inner_cov = (0.5 - (sd + border_w)).clamp(0.0, 1.0);
                    let border_cov = (fill_cov - inner_cov).max(0.0);
                    if inner_cov > 0.0 {
                        self.blend_px(
                            px,
                            py,
                            fill.r,
                            fill.g,
                            fill.b,
                            inner_cov * (fill.a as f32 / 255.0),
                        );
                    }
                    if border_cov > 0.0 {
                        self.blend_px(px, py, bc.r, bc.g, bc.b, border_cov * (bc.a as f32 / 255.0));
                    }
                } else {
                    self.blend_px(
                        px,
                        py,
                        fill.r,
                        fill.g,
                        fill.b,
                        fill_cov * (fill.a as f32 / 255.0),
                    );
                }
            }
        }
    }

    /// Draws a frosted Frutiger Aero glass card with layered shadow and bright 1px top specular rim.
    pub(crate) fn draw_glass_card(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius: f32,
        strong: bool,
        t: &AeroTheme,
    ) {
        if w <= 0 || h <= 0 {
            return;
        }
        // Soft layered drop shadow.
        for (sy, expand, alpha_mul) in [(3, 2, 0.45f32), (2, 1, 0.75)] {
            let sa = (t.shadow_color.a as f32 * alpha_mul).round() as u8;
            self.draw_rounded_rect(
                x - expand,
                y + sy,
                w + expand * 2,
                h + expand,
                radius + expand as f32,
                RgbaF::new(t.shadow_color.r, t.shadow_color.g, t.shadow_color.b, sa),
                None,
                0.0,
            );
        }

        let fill = if strong {
            t.glass_fill_strong
        } else {
            t.glass_fill
        };
        self.draw_rounded_rect(x, y, w, h, radius, fill, Some(t.glass_border), 1.0);

        // Crisp pearlescent upper sheen inside card.
        let inner_x = x + 1;
        let inner_y = y + 1;
        let inner_w = w - 2;
        let sheen_h = (h / 3).clamp(8, 22);
        let rad = (radius - 1.0).max(1.0);
        let cx = inner_x as f32 + inner_w as f32 * 0.5;
        let cy = y as f32 + h as f32 * 0.5;
        let hw = inner_w as f32 * 0.5;
        let hh = (h as f32 - 2.0) * 0.5;

        let x0 = inner_x.max(self.clip.0);
        let x1 = (inner_x + inner_w).min(self.clip.2);
        let y0 = inner_y.max(self.clip.1);
        let y1 = (inner_y + sheen_h).min(self.clip.3);

        for py in y0..y1 {
            let fy = py as f32 + 0.5 - cy;
            let row_t = (py - inner_y) as f32 / sheen_h.max(1) as f32;
            let sheen_a = (1.0 - row_t)
                * (t.glass_rim.a as f32 / 255.0)
                * (if py == inner_y { 0.92 } else { 0.28 });
            for px in x0..x1 {
                let fx = px as f32 + 0.5 - cx;
                let sd = sd_rounded_box(fx, fy, hw, hh, rad);
                let cov = (0.5 - sd).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend_px(
                        px,
                        py,
                        t.glass_rim.r,
                        t.glass_rim.g,
                        t.glass_rim.b,
                        cov * sheen_a,
                    );
                }
            }
        }
    }

    /// Draws a 2-stage glossy Frutiger Aero / Aqua pill button.
    pub(crate) fn draw_gloss_button(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius: f32,
        style: ButtonStyle,
        hovered: bool,
        pressed: bool,
        t: &AeroTheme,
    ) {
        if w <= 0 || h <= 0 {
            return;
        }
        let (top_c, bot_c, border) = match style {
            ButtonStyle::Aqua => (t.aqua_top, t.aqua_bottom, t.aqua_border),
            ButtonStyle::Emerald => (t.emerald_top, t.emerald_bottom, t.emerald_border),
            ButtonStyle::Neutral => (t.neutral_top, t.neutral_bottom, t.neutral_border),
        };
        let (top_c, bot_c) = if pressed {
            (bot_c, top_c)
        } else {
            (top_c, bot_c)
        };

        // Subtle outer glow on hover or accent.
        if hovered || !matches!(style, ButtonStyle::Neutral) {
            let glow_a = if hovered { 68 } else { 32 };
            self.draw_rounded_rect(
                x - 1,
                y + 1,
                w + 2,
                h + 2,
                radius + 1.0,
                RgbaF::new(bot_c.r, bot_c.g, bot_c.b, glow_a),
                None,
                0.0,
            );
        }

        let rad = radius.min(w as f32 * 0.5).min(h as f32 * 0.5);
        let cx = x as f32 + w as f32 * 0.5;
        let cy = y as f32 + h as f32 * 0.5;
        let hw = w as f32 * 0.5;
        let hh = h as f32 * 0.5;

        let x0 = (x - 1).max(self.clip.0);
        let y0 = (y - 1).max(self.clip.1);
        let x1 = (x + w + 1).min(self.clip.2);
        let y1 = (y + h + 1).min(self.clip.3);

        for py in y0..y1 {
            let v = ((py - y) as f32 / h.max(1) as f32).clamp(0.0, 1.0);
            let fy = py as f32 + 0.5 - cy;
            let mut br = lerp(top_c.r, bot_c.r, v);
            let mut bg = lerp(top_c.g, bot_c.g, v);
            let mut bb = lerp(top_c.b, bot_c.b, v);

            // Stage 1: Classic curved glossy upper reflection band (Aero/Aqua signature).
            if v < 0.52 && !pressed {
                let g_t = 1.0 - (v / 0.52);
                let gloss = 0.22 + 0.42 * g_t * g_t;
                br = br * (1.0 - gloss) + 255.0 * gloss;
                bg = bg * (1.0 - gloss) + 255.0 * gloss;
                bb = bb * (1.0 - gloss) + 255.0 * gloss;
            }
            // Stage 2: Lower caustic bounce sheen.
            if v > 0.72 {
                let c_t = (v - 0.72) / 0.28;
                let bounce = c_t
                    * c_t
                    * (if matches!(style, ButtonStyle::Neutral) {
                        0.14
                    } else {
                        0.28
                    });
                br = (br + bounce * 180.0).min(255.0);
                bg = (bg + bounce * 220.0).min(255.0);
                bb = (bb + bounce * 240.0).min(255.0);
            }
            if hovered && !pressed {
                br = (br + 18.0).min(255.0);
                bg = (bg + 18.0).min(255.0);
                bb = (bb + 18.0).min(255.0);
            }

            for px in x0..x1 {
                let fx = px as f32 + 0.5 - cx;
                let sd = sd_rounded_box(fx, fy, hw, hh, rad);
                let fill_cov = (0.5 - sd).clamp(0.0, 1.0);
                if fill_cov <= 0.0 {
                    continue;
                }
                let inner_cov = (0.5 - (sd + 1.0)).clamp(0.0, 1.0);
                let border_cov = (fill_cov - inner_cov).max(0.0);
                if inner_cov > 0.0 {
                    self.blend_px(
                        px,
                        py,
                        br.round().clamp(0.0, 255.0) as u8,
                        bg.round().clamp(0.0, 255.0) as u8,
                        bb.round().clamp(0.0, 255.0) as u8,
                        inner_cov,
                    );
                }
                if border_cov > 0.0 {
                    self.blend_px(
                        px,
                        py,
                        border.r,
                        border.g,
                        border.b,
                        border_cov * (border.a as f32 / 255.0),
                    );
                }
            }
        }
    }

    /// Draws the signature Frutiger Aero luminous brand orb.
    pub(crate) fn draw_brand_orb(&mut self, cx: f32, cy: f32, radius: f32) {
        let x0 = ((cx - radius - 2.0).floor() as i32).max(self.clip.0);
        let y0 = ((cy - radius - 2.0).floor() as i32).max(self.clip.1);
        let x1 = ((cx + radius + 2.0).ceil() as i32).min(self.clip.2);
        let y1 = ((cy + radius + 2.0).ceil() as i32).min(self.clip.3);

        for py in y0..y1 {
            for px in x0..x1 {
                let dx = px as f32 + 0.5 - cx;
                let dy = py as f32 + 0.5 - cy;
                let dist = (dx * dx + dy * dy).sqrt();
                let cov = (radius + 0.6 - dist).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    continue;
                }
                let nx = dx / radius;
                let ny = dy / radius;
                let nz = (1.0 - (nx * nx + ny * ny).min(1.0)).sqrt();
                let t = (ny * 0.5 + 0.5).clamp(0.0, 1.0);
                let mut r = 8.0 * (1.0 - t) + 20.0 * t;
                let mut g = 88.0 * (1.0 - t) + 202.0 * t;
                let mut b = 228.0 * (1.0 - t) + 230.0 * t;

                // Emerald caustic bounce.
                let caust = (ny - 0.35).max(0.0).powi(2) * 1.8;
                g = (g + caust * 90.0).min(255.0);

                // Upper curved glass reflection.
                let rd = ((nx / 0.66).powi(2) + ((ny + 0.42) / 0.42).powi(2)).sqrt();
                let gloss = (1.0 - rd).clamp(0.0, 1.0).powf(1.4) * 0.85;
                r = r * (1.0 - gloss) + 255.0 * gloss;
                g = g * (1.0 - gloss) + 255.0 * gloss;
                b = b * (1.0 - gloss) + 255.0 * gloss;

                // Crisp rim highlight.
                let rim = (1.0 - nz).powf(3.0) * 0.5;
                r = (r + rim * 160.0).min(255.0);
                g = (g + rim * 220.0).min(255.0);
                b = (b + rim * 255.0).min(255.0);

                self.blend_px(px, py, r as u8, g as u8, b as u8, cov);
            }
        }
    }

    /// Draws a glossy crystal liquid slider with spherical water-droplet thumb.
    pub(crate) fn draw_liquid_slider(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        norm: f32,
        hovered: bool,
        t: &AeroTheme,
    ) {
        let norm = norm.clamp(0.0, 1.0);
        let pad = 8i32;
        let tx = x + pad;
        let tw = (w - pad * 2).max(8);
        let track_h = 7i32;
        let track_y = y + (h - track_h) / 2;
        let track_r = track_h as f32 * 0.5;

        // Recessed crystal trough.
        self.draw_rounded_rect(
            tx,
            track_y,
            tw,
            track_h,
            track_r,
            t.trough_fill,
            Some(t.trough_border),
            1.0,
        );

        // Glowing aqua liquid fill.
        let fill_w = ((tw as f32 * norm).round() as i32).clamp(0, tw);
        if fill_w > 2 {
            self.draw_gloss_button(
                tx,
                track_y,
                fill_w,
                track_h,
                track_r,
                ButtonStyle::Aqua,
                false,
                false,
                t,
            );
        }

        // Spherical glossy water-droplet thumb.
        let thumb_r = if hovered { 8.0f32 } else { 7.0f32 };
        let thumb_cx = tx as f32 + norm * tw as f32;
        let thumb_cy = y as f32 + h as f32 * 0.5;

        // Soft shadow underneath droplet.
        self.draw_circle(
            thumb_cx,
            thumb_cy + 1.5,
            thumb_r + 1.0,
            RgbaF::new(t.shadow_color.r, t.shadow_color.g, t.shadow_color.b, 80),
        );

        let x0 = ((thumb_cx - thumb_r - 1.0).floor() as i32).max(self.clip.0);
        let y0 = ((thumb_cy - thumb_r - 1.0).floor() as i32).max(self.clip.1);
        let x1 = ((thumb_cx + thumb_r + 1.0).ceil() as i32).min(self.clip.2);
        let y1 = ((thumb_cy + thumb_r + 1.0).ceil() as i32).min(self.clip.3);

        for py in y0..y1 {
            for px in x0..x1 {
                let dx = px as f32 + 0.5 - thumb_cx;
                let dy = py as f32 + 0.5 - thumb_cy;
                let d = (dx * dx + dy * dy).sqrt();
                let cov = (thumb_r + 0.5 - d).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    continue;
                }
                let nx = dx / thumb_r;
                let ny = dy / thumb_r;
                if d > thumb_r - 1.2 {
                    self.blend_px(
                        px,
                        py,
                        t.aqua_border.r,
                        t.aqua_border.g,
                        t.aqua_border.b,
                        cov * 0.92,
                    );
                    continue;
                }
                // Pearl white sphere with subtle aqua lower refraction & upper-left glint.
                let base_r = 248.0 - ny.max(0.0) * 58.0;
                let base_g = 252.0 - ny.max(0.0) * 26.0;
                let base_b: f32 = 255.0;
                let glint = (1.0 - ((nx + 0.34).powi(2) + (ny + 0.38).powi(2)).sqrt() * 2.4)
                    .clamp(0.0, 1.0);
                let r = (base_r + glint * 60.0).min(255.0) as u8;
                let g = (base_g + glint * 40.0).min(255.0) as u8;
                let b = (base_b).min(255.0) as u8;
                self.blend_px(px, py, r, g, b, cov);
            }
        }
    }

    pub(crate) fn draw_circle(&mut self, cx: f32, cy: f32, radius: f32, col: RgbaF) {
        let x0 = ((cx - radius - 1.0).floor() as i32).max(self.clip.0);
        let y0 = ((cy - radius - 1.0).floor() as i32).max(self.clip.1);
        let x1 = ((cx + radius + 1.0).ceil() as i32).min(self.clip.2);
        let y1 = ((cy + radius + 1.0).ceil() as i32).min(self.clip.3);
        let base_a = col.a as f32 / 255.0;
        for py in y0..y1 {
            for px in x0..x1 {
                let dx = px as f32 + 0.5 - cx;
                let dy = py as f32 + 0.5 - cy;
                let cov = (radius + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend_px(px, py, col.r, col.g, col.b, cov * base_a);
                }
            }
        }
    }

    /// Draws a glossy pill toggle switch (Eco-Emerald when ON).
    pub(crate) fn draw_toggle(&mut self, x: i32, y: i32, w: i32, h: i32, on: bool, t: &AeroTheme) {
        let rad = h as f32 * 0.5;
        if on {
            self.draw_gloss_button(x, y, w, h, rad, ButtonStyle::Emerald, false, false, t);
        } else {
            self.draw_rounded_rect(x, y, w, h, rad, t.trough_fill, Some(t.trough_border), 1.0);
        }
        let knob_r = (h as f32 * 0.5) - 2.5;
        let knob_cx = if on {
            x as f32 + w as f32 - rad
        } else {
            x as f32 + rad
        };
        let knob_cy = y as f32 + rad;
        self.draw_circle(
            knob_cx,
            knob_cy + 1.0,
            knob_r + 0.5,
            RgbaF::new(0, 20, 40, 50),
        );
        self.draw_circle(knob_cx, knob_cy, knob_r, RgbaF::rgb(252, 254, 255));
    }

    /// Draws a color swatch tile with glossy subtle bevel.
    pub(crate) fn draw_swatch(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        c: Rgb,
        selected: bool,
        t: &AeroTheme,
    ) {
        let border = if selected {
            t.aqua_border
        } else {
            t.glass_border
        };
        self.draw_rounded_rect(
            x,
            y,
            w,
            h,
            6.0,
            RgbaF::rgb(c.r, c.g, c.b),
            Some(border),
            if selected { 2.0 } else { 1.0 },
        );
        // Subtle top glass edge highlight.
        self.draw_rounded_rect(
            x + 2,
            y + 2,
            w - 4,
            ((h - 4) / 3).max(2),
            3.0,
            RgbaF::new(255, 255, 255, 58),
            None,
            0.0,
        );
    }

    /// Draws a glowing crystal progress bar.
    pub(crate) fn draw_progress_bar(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        frac: f32,
        t: &AeroTheme,
    ) {
        let r = h as f32 * 0.5;
        self.draw_rounded_rect(x, y, w, h, r, t.trough_fill, Some(t.trough_border), 1.0);
        let fw = ((w as f32 * frac.clamp(0.0, 1.0)).round() as i32).clamp(0, w);
        if fw > 4 {
            self.draw_gloss_button(x, y, fw, h, r, ButtonStyle::Emerald, false, false, t);
        }
    }

    /// Renders an RGBA8 image into the viewport with crisp nearest-neighbor (>100%)
    /// or smooth bilinear (<100%) scaling, supporting Before / Split / After comparison.
    pub(crate) fn blit_viewport_compare(
        &mut self,
        vp: (i32, i32, i32, i32),
        orig_rgba: &[u8],
        dither_rgba: &[u8],
        img_w: u32,
        img_h: u32,
        zoom: f32,
        pan_x: f32,
        pan_y: f32,
        view_mode: u8, // 0=Before, 1=Split, 2=After
        split_pos: f32,
        t: &AeroTheme,
    ) {
        let (vx, vy, vw, vh) = vp;
        if vw <= 0 || vh <= 0 || img_w == 0 || img_h == 0 {
            return;
        }
        let draw_w = (img_w as f32 * zoom).round().max(1.0);
        let draw_h = (img_h as f32 * zoom).round().max(1.0);
        let left = vx as f32 + (vw as f32 - draw_w) * 0.5 + pan_x;
        let top = vy as f32 + (vh as f32 - draw_h) * 0.5 + pan_y;

        // Subtle soft drop shadow framing the image inside the neutral surround.
        self.draw_rounded_rect(
            left.round() as i32 - 2,
            top.round() as i32 + 2,
            draw_w.round() as i32 + 4,
            draw_h.round() as i32 + 4,
            4.0,
            RgbaF::new(t.shadow_color.r, t.shadow_color.g, t.shadow_color.b, 48),
            None,
            0.0,
        );

        let split_x = (left + draw_w * split_pos.clamp(0.0, 1.0)).round() as i32;
        let use_nn = zoom >= 1.0;

        let ix0 = (left.floor() as i32).max(vx).max(self.clip.0);
        let iy0 = (top.floor() as i32).max(vy).max(self.clip.1);
        let ix1 = ((left + draw_w).ceil() as i32)
            .min(vx + vw)
            .min(self.clip.2);
        let iy1 = ((top + draw_h).ceil() as i32).min(vy + vh).min(self.clip.3);

        let iw = img_w as usize;
        let ih = img_h as usize;

        for py in iy0..iy1 {
            let sy_f = ((py as f32 + 0.5 - top) / draw_h) * img_h as f32 - 0.5;
            let row = (py as usize) * (self.w as usize) * 4;
            for px in ix0..ix1 {
                let sx_f = ((px as f32 + 0.5 - left) / draw_w) * img_w as f32 - 0.5;
                let use_orig = match view_mode {
                    0 => true,
                    2 => false,
                    _ => px < split_x,
                };
                let src = if use_orig { orig_rgba } else { dither_rgba };
                let (r, g, b) = if use_nn {
                    let sx = (sx_f + 0.5).floor().clamp(0.0, (iw - 1) as f32) as usize;
                    let sy = (sy_f + 0.5).floor().clamp(0.0, (ih - 1) as f32) as usize;
                    let p = (sy * iw + sx) * 4;
                    (src[p], src[p + 1], src[p + 2])
                } else {
                    sample_bilinear(src, iw, ih, sx_f, sy_f)
                };
                let p = row + (px as usize) * 4;
                self.buf[p] = b;
                self.buf[p + 1] = g;
                self.buf[p + 2] = r;
                self.buf[p + 3] = 255;
            }
        }

        // Translucent glowing crystal Before / After split divider handle.
        if view_mode == 1 {
            let dx = split_x.clamp(vx + 2, vx + vw - 2);
            let dy0 = (top.floor() as i32).max(vy);
            let dy1 = ((top + draw_h).ceil() as i32).min(vy + vh);
            for py in dy0..dy1 {
                self.blend_px(dx - 2, py, 0x3E, 0xC5, 0xFF, 0.25);
                self.blend_px(dx - 1, py, 0xFF, 0xFF, 0xFF, 0.65);
                self.blend_px(dx, py, 0xFF, 0xFF, 0xFF, 0.96);
                self.blend_px(dx + 1, py, 0x0A, 0x7E, 0xE6, 0.72);
                self.blend_px(dx + 2, py, 0x3E, 0xC5, 0xFF, 0.25);
            }
            let cy = (dy0 + dy1) as f32 * 0.5;
            self.draw_circle(dx as f32, cy + 2.0, 15.0, RgbaF::new(0, 35, 70, 75));
            self.draw_gloss_button(
                dx - 13,
                cy.round() as i32 - 13,
                26,
                26,
                13.0,
                ButtonStyle::Aqua,
                false,
                false,
                t,
            );
            // Tiny crisp left/right chevron bars inside handle.
            for py in (cy.round() as i32 - 5)..=(cy.round() as i32 + 5) {
                self.blend_px(dx - 4, py, 255, 255, 255, 0.9);
                self.blend_px(dx + 4, py, 255, 255, 255, 0.9);
            }
        }
    }
}

#[inline]
fn lerp(a: u8, b: u8, t: f32) -> f32 {
    a as f32 * (1.0 - t) + b as f32 * t
}

#[inline]
fn sd_rounded_box(px: f32, py: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let qx = px.abs() - hw + r;
    let qy = py.abs() - hh + r;
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

#[inline]
fn sample_bilinear(src: &[u8], w: usize, h: usize, sx: f32, sy: f32) -> (u8, u8, u8) {
    let x = sx.clamp(0.0, (w - 1) as f32);
    let y = sy.clamp(0.0, (h - 1) as f32);
    let x0 = x.floor() as usize;
    let y0 = y.floor() as usize;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;

    let p00 = (y0 * w + x0) * 4;
    let p10 = (y0 * w + x1) * 4;
    let p01 = (y1 * w + x0) * 4;
    let p11 = (y1 * w + x1) * 4;

    let bilerp = |ch: usize| -> u8 {
        let top = src[p00 + ch] as f32 * (1.0 - fx) + src[p10 + ch] as f32 * fx;
        let bot = src[p01 + ch] as f32 * (1.0 - fx) + src[p11 + ch] as f32 * fx;
        (top * (1.0 - fy) + bot * fy).round().clamp(0.0, 255.0) as u8
    };
    (bilerp(0), bilerp(1), bilerp(2))
}

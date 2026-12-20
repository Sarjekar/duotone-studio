use crate::color::Rgb;
use crate::config::PixelShape;

/// Zero-alloc pixel geometry rasterizer for indexed palettes (strictly preserves exact palette colors).
pub fn rasterize_indexed(
    grid_idx: &[u8],
    palette: &[Rgb],
    gw: usize,
    gh: usize,
    out_idx: &mut [u8],
    out_rgba: &mut [u8],
    out_w: usize,
    out_h: usize,
    shape: PixelShape,
    gap_pct: f32,
    paper: Rgb,
) {
    let gap = (gap_pct / 100.0).clamp(0.0, 0.5);
    let paper_idx = palette
        .iter()
        .position(|&c| c == paper)
        .unwrap_or_else(|| palette.len().saturating_sub(1)) as u8;

    // Fast path: strict nearest-neighbor Square with zero gap.
    if shape == PixelShape::Square && gap < 0.001 {
        let mut x_map = vec![0usize; out_w];
        for (x, slot) in x_map.iter_mut().enumerate() {
            *slot = (x * gw) / out_w.max(1);
        }
        for y in 0..out_h {
            let gy = (y * gh) / out_h.max(1);
            let grow = gy * gw;
            let orow = y * out_w;
            for (x, &gx) in x_map.iter().enumerate() {
                let pi = grid_idx[grow + gx];
                out_idx[orow + x] = pi;
                let c = palette[(pi as usize).min(palette.len() - 1)];
                let p = (orow + x) * 4;
                out_rgba[p] = c.r;
                out_rgba[p + 1] = c.g;
                out_rgba[p + 2] = c.b;
                out_rgba[p + 3] = 255;
            }
        }
        return;
    }

    let half_active = 0.5 * (1.0 - gap);
    let r2 = half_active * half_active;
    let inv_ow = gw as f32 / out_w.max(1) as f32;
    let inv_oh = gh as f32 / out_h.max(1) as f32;

    for y in 0..out_h {
        let fy = (y as f32 + 0.5) * inv_oh;
        let gy = (fy.floor() as usize).min(gh.saturating_sub(1));
        let dy = (fy - (gy as f32 + 0.5)).abs();
        let grow = gy * gw;
        let orow = y * out_w;

        for x in 0..out_w {
            let fx = (x as f32 + 0.5) * inv_ow;
            let gx = (fx.floor() as usize).min(gw.saturating_sub(1));
            let dx = (fx - (gx as f32 + 0.5)).abs();

            let inside = match shape {
                PixelShape::Square => dx <= half_active && dy <= half_active,
                PixelShape::Round => dx * dx + dy * dy <= r2,
                PixelShape::Diamond => {
                    dx + dy <= half_active * 1.15 && dx <= half_active && dy <= half_active
                }
            };

            let pi = if inside {
                grid_idx[grow + gx]
            } else {
                paper_idx
            };
            out_idx[orow + x] = pi;
            let c = palette[(pi as usize).min(palette.len() - 1)];
            let p = (orow + x) * 4;
            out_rgba[p] = c.r;
            out_rgba[p + 1] = c.g;
            out_rgba[p + 2] = c.b;
            out_rgba[p + 3] = 255;
        }
    }
}

/// Zero-alloc pixel geometry rasterizer for RGB / preserved-alpha output.
pub fn rasterize_grid(
    grid_rgb: &[u8],
    grid_alpha: &[f32],
    gw: usize,
    gh: usize,
    out_rgba: &mut [u8],
    out_w: usize,
    out_h: usize,
    shape: PixelShape,
    gap_pct: f32,
    paper: Rgb,
    preserve_alpha: bool,
) {
    let gap = (gap_pct / 100.0).clamp(0.0, 0.5);

    if shape == PixelShape::Square && gap < 0.001 {
        let mut x_map = vec![0usize; out_w];
        for (x, slot) in x_map.iter_mut().enumerate() {
            *slot = (x * gw) / out_w.max(1);
        }
        for y in 0..out_h {
            let gy = (y * gh) / out_h.max(1);
            let grow = gy * gw;
            let orow = y * out_w;
            for (x, &gx) in x_map.iter().enumerate() {
                let gi = grow + gx;
                let a = if preserve_alpha {
                    (grid_alpha[gi].clamp(0.0, 1.0) * 255.0).round() as u8
                } else {
                    255
                };
                let p = (orow + x) * 4;
                out_rgba[p] = grid_rgb[gi * 3];
                out_rgba[p + 1] = grid_rgb[gi * 3 + 1];
                out_rgba[p + 2] = grid_rgb[gi * 3 + 2];
                out_rgba[p + 3] = a;
            }
        }
        return;
    }

    let half_active = 0.5 * (1.0 - gap);
    let r2 = half_active * half_active;
    let inv_ow = gw as f32 / out_w.max(1) as f32;
    let inv_oh = gh as f32 / out_h.max(1) as f32;

    for y in 0..out_h {
        let fy = (y as f32 + 0.5) * inv_oh;
        let gy = (fy.floor() as usize).min(gh.saturating_sub(1));
        let dy = (fy - (gy as f32 + 0.5)).abs();
        let grow = gy * gw;
        let orow = y * out_w;

        for x in 0..out_w {
            let fx = (x as f32 + 0.5) * inv_ow;
            let gx = (fx.floor() as usize).min(gw.saturating_sub(1));
            let dx = (fx - (gx as f32 + 0.5)).abs();

            let inside = match shape {
                PixelShape::Square => dx <= half_active && dy <= half_active,
                PixelShape::Round => dx * dx + dy * dy <= r2,
                PixelShape::Diamond => {
                    dx + dy <= half_active * 1.15 && dx <= half_active && dy <= half_active
                }
            };

            let p = (orow + x) * 4;
            if inside {
                let gi = grow + gx;
                out_rgba[p] = grid_rgb[gi * 3];
                out_rgba[p + 1] = grid_rgb[gi * 3 + 1];
                out_rgba[p + 2] = grid_rgb[gi * 3 + 2];
                out_rgba[p + 3] = if preserve_alpha {
                    (grid_alpha[gi].clamp(0.0, 1.0) * 255.0).round() as u8
                } else {
                    255
                };
            } else {
                out_rgba[p] = paper.r;
                out_rgba[p + 1] = paper.g;
                out_rgba[p + 2] = paper.b;
                out_rgba[p + 3] = if preserve_alpha { 0 } else { 255 };
            }
        }
    }
}

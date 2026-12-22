//! High-speed parallel pixel geometry rasterizer with pre-packed `u32` RGBA palette writes
//! and division-free nearest-neighbor row replication.

use crate::color::Rgb;
use crate::config::PixelShape;
use crate::pool;

#[inline]
fn pack_rgba(c: Rgb, a: u8) -> u32 {
    u32::from_ne_bytes([c.r, c.g, c.b, a])
}

/// Zero-alloc pixel geometry rasterizer for indexed palettes (strictly preserves exact palette colors).
/// Passing `out_idx = None` skips writing palette indices (fast preview / video path).
#[allow(clippy::too_many_arguments)]
pub fn rasterize_indexed_opt(
    grid_idx: &[u8],
    palette: &[Rgb],
    gw: usize,
    gh: usize,
    mut out_idx: Option<&mut [u8]>,
    out_rgba: &mut [u8],
    out_w: usize,
    out_h: usize,
    shape: PixelShape,
    gap_pct: f32,
    paper: Rgb,
) {
    if out_w == 0 || out_h == 0 || gw == 0 || gh == 0 || palette.is_empty() {
        return;
    }
    let gap = (gap_pct / 100.0).clamp(0.0, 0.5);
    let paper_idx = palette
        .iter()
        .position(|&c| c == paper)
        .unwrap_or_else(|| palette.len().saturating_sub(1)) as u8;

    let mut pal_u32 = [0u32; 256];
    let pal_len = palette.len().min(256);
    for i in 0..pal_len {
        pal_u32[i] = pack_rgba(palette[i], 255);
    }
    let paper_u32 = pal_u32[(paper_idx as usize).min(pal_len - 1)];
    let pal_max = pal_len - 1;

    // Fast path: strict nearest-neighbor Square with zero gap.
    if shape == PixelShape::Square && gap < 0.001 {
        let same_size = gw == out_w && gh == out_h;
        let is_int_scale = out_w.is_multiple_of(gw) && out_h.is_multiple_of(gh);

        if same_size {
            if let Some(ref mut idx_dst) = out_idx {
                idx_dst[..gw * gh].copy_from_slice(&grid_idx[..gw * gh]);
            }
            let row_bytes = out_w * 4;
            pool::parallel_rows_mut(out_rgba, row_bytes, 16, |y0, dst_chunk| {
                let rows = dst_chunk.len() / row_bytes;
                for ly in 0..rows {
                    let g_row = &grid_idx[(y0 + ly) * gw..(y0 + ly + 1) * gw];
                    let o_row = &mut dst_chunk[ly * row_bytes..(ly + 1) * row_bytes];
                    for (x, px) in o_row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                        let pi = (g_row[x] as usize).min(pal_max);
                        *px = pal_u32[pi].to_ne_bytes();
                    }
                }
            });
            return;
        }

        if is_int_scale && out_idx.is_none() {
            let sx = out_w / gw;
            let sy = out_h / gh;
            let row_bytes = out_w * 4;
            let macro_row_bytes = row_bytes * sy;
            // Parallel by macro rows: build line 0 once per macro row, then replicate `sy - 1` times!
            pool::parallel_rows_mut(out_rgba, macro_row_bytes, 8, |gy0, dst_chunk| {
                let macro_rows = dst_chunk.len() / macro_row_bytes;
                for lgy in 0..macro_rows {
                    let gy = gy0 + lgy;
                    let g_row = &grid_idx[gy * gw..(gy + 1) * gw];
                    let block = &mut dst_chunk[lgy * macro_row_bytes..(lgy + 1) * macro_row_bytes];
                    let (first_line, dup_lines) = block.split_at_mut(row_bytes);
                    let mut ox = 0usize;
                    for &pi_raw in g_row {
                        let c = pal_u32[(pi_raw as usize).min(pal_max)].to_ne_bytes();
                        for _ in 0..sx {
                            let p = ox * 4;
                            first_line[p..p + 4].copy_from_slice(&c);
                            ox += 1;
                        }
                    }
                    for dup in dup_lines.chunks_exact_mut(row_bytes) {
                        dup.copy_from_slice(first_line);
                    }
                }
            });
            return;
        }

        // General NN with 16.16 fixed-point stepping (zero per-pixel division!).
        let step_x = ((gw as u64) << 16) / out_w as u64;
        let row_bytes = out_w * 4;
        if let Some(idx_dst) = out_idx {
            // Write both rgba and idx in parallel.
            let idx_addr = idx_dst.len();
            let _ = idx_addr;
            for y in 0..out_h {
                let gy = (y * gh) / out_h;
                let g_row = &grid_idx[gy * gw..(gy + 1) * gw];
                let o_row = &mut out_rgba[y * row_bytes..(y + 1) * row_bytes];
                let i_row = &mut idx_dst[y * out_w..(y + 1) * out_w];
                let mut fx = 0u64;
                for x in 0..out_w {
                    let gx = ((fx >> 16) as usize).min(gw - 1);
                    let pi_raw = g_row[gx];
                    i_row[x] = pi_raw;
                    let c = pal_u32[(pi_raw as usize).min(pal_max)].to_ne_bytes();
                    o_row[x * 4..x * 4 + 4].copy_from_slice(&c);
                    fx += step_x;
                }
            }
        } else {
            pool::parallel_rows_mut(out_rgba, row_bytes, 16, |y0, dst_chunk| {
                let rows = dst_chunk.len() / row_bytes;
                let mut prev_gy = usize::MAX;
                let mut prev_start = 0usize;
                for ly in 0..rows {
                    let y = y0 + ly;
                    let gy = (y * gh) / out_h;
                    let dst_start = ly * row_bytes;
                    if gy == prev_gy {
                        let (src_part, dst_part) = dst_chunk.split_at_mut(dst_start);
                        dst_part[..row_bytes]
                            .copy_from_slice(&src_part[prev_start..prev_start + row_bytes]);
                        continue;
                    }
                    let g_row = &grid_idx[gy * gw..(gy + 1) * gw];
                    let o_row = &mut dst_chunk[dst_start..dst_start + row_bytes];
                    let mut fx = 0u64;
                    for px in o_row.as_chunks_mut::<4>().0.iter_mut() {
                        let gx = ((fx >> 16) as usize).min(gw - 1);
                        let pi = (g_row[gx] as usize).min(pal_max);
                        *px = pal_u32[pi].to_ne_bytes();
                        fx += step_x;
                    }
                    prev_gy = gy;
                    prev_start = dst_start;
                }
            });
        }
        return;
    }

    // Shaped pixel geometry (Square+Gap, Round Dot, exact Diamond).
    let half_active = 0.5 * (1.0 - gap);
    let r2 = half_active * half_active;
    let inv_ow = gw as f32 / out_w as f32;
    let inv_oh = gh as f32 / out_h as f32;
    let row_bytes = out_w * 4;
    let scale_approx = (out_w as f32 / gw as f32).min(out_h as f32 / gh as f32);

    let shape_fn = |dx: f32, dy: f32| -> bool {
        match shape {
            PixelShape::Square => dx <= half_active && dy <= half_active,
            PixelShape::Round => dx * dx + dy * dy <= r2,
            // Exact mathematical diamond (`|dx| + |dy| <= half_active`, BUG-CORE-07 fix!).
            PixelShape::Diamond => {
                dx + dy <= half_active || (scale_approx < 1.5 && dx < 0.01 && dy < 0.01)
            }
        }
    };

    if let Some(idx_dst) = out_idx {
        for y in 0..out_h {
            let fy = (y as f32 + 0.5) * inv_oh;
            let gy = (fy.floor() as usize).min(gh - 1);
            let dy = (fy - (gy as f32 + 0.5)).abs();
            let g_row = &grid_idx[gy * gw..(gy + 1) * gw];
            let o_row = &mut out_rgba[y * row_bytes..(y + 1) * row_bytes];
            let i_row = &mut idx_dst[y * out_w..(y + 1) * out_w];
            for x in 0..out_w {
                let fx = (x as f32 + 0.5) * inv_ow;
                let gx = (fx.floor() as usize).min(gw - 1);
                let dx = (fx - (gx as f32 + 0.5)).abs();
                let (pi_raw, col) = if shape_fn(dx, dy) {
                    let pi = g_row[gx];
                    (pi, pal_u32[(pi as usize).min(pal_max)])
                } else {
                    (paper_idx, paper_u32)
                };
                i_row[x] = pi_raw;
                o_row[x * 4..x * 4 + 4].copy_from_slice(&col.to_ne_bytes());
            }
        }
    } else {
        pool::parallel_rows_mut(out_rgba, row_bytes, 16, |y0, dst_chunk| {
            let rows = dst_chunk.len() / row_bytes;
            for ly in 0..rows {
                let y = y0 + ly;
                let fy = (y as f32 + 0.5) * inv_oh;
                let gy = (fy.floor() as usize).min(gh - 1);
                let dy = (fy - (gy as f32 + 0.5)).abs();
                let g_row = &grid_idx[gy * gw..(gy + 1) * gw];
                let o_row = &mut dst_chunk[ly * row_bytes..(ly + 1) * row_bytes];
                for (x, px) in o_row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let fx = (x as f32 + 0.5) * inv_ow;
                    let gx = (fx.floor() as usize).min(gw - 1);
                    let dx = (fx - (gx as f32 + 0.5)).abs();
                    let col = if shape_fn(dx, dy) {
                        pal_u32[(g_row[gx] as usize).min(pal_max)]
                    } else {
                        paper_u32
                    };
                    *px = col.to_ne_bytes();
                }
            }
        });
    }
}

/// Zero-alloc pixel geometry rasterizer for indexed palettes (strictly preserves exact palette colors).
#[allow(clippy::too_many_arguments)]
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
    rasterize_indexed_opt(
        grid_idx,
        palette,
        gw,
        gh,
        Some(out_idx),
        out_rgba,
        out_w,
        out_h,
        shape,
        gap_pct,
        paper,
    );
}

/// Zero-alloc pixel geometry rasterizer for RGB / preserved-alpha output.
#[allow(clippy::too_many_arguments)]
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
    if out_w == 0 || out_h == 0 || gw == 0 || gh == 0 {
        return;
    }
    let gap = (gap_pct / 100.0).clamp(0.0, 0.5);
    let row_bytes = out_w * 4;

    if shape == PixelShape::Square && gap < 0.001 {
        let step_x = ((gw as u64) << 16) / out_w as u64;
        pool::parallel_rows_mut(out_rgba, row_bytes, 16, |y0, dst_chunk| {
            let rows = dst_chunk.len() / row_bytes;
            let mut prev_gy = usize::MAX;
            let mut prev_start = 0usize;
            for ly in 0..rows {
                let y = y0 + ly;
                let gy = (y * gh) / out_h;
                let dst_start = ly * row_bytes;
                if gy == prev_gy {
                    let (src_part, dst_part) = dst_chunk.split_at_mut(dst_start);
                    dst_part[..row_bytes]
                        .copy_from_slice(&src_part[prev_start..prev_start + row_bytes]);
                    continue;
                }
                let grow = gy * gw;
                let o_row = &mut dst_chunk[dst_start..dst_start + row_bytes];
                let mut fx = 0u64;
                for px in o_row.as_chunks_mut::<4>().0.iter_mut() {
                    let gx = ((fx >> 16) as usize).min(gw - 1);
                    let gi = grow + gx;
                    let a = if preserve_alpha {
                        (grid_alpha[gi].clamp(0.0, 1.0) * 255.0).round() as u8
                    } else {
                        255
                    };
                    px[0] = grid_rgb[gi * 3];
                    px[1] = grid_rgb[gi * 3 + 1];
                    px[2] = grid_rgb[gi * 3 + 2];
                    px[3] = a;
                    fx += step_x;
                }
                prev_gy = gy;
                prev_start = dst_start;
            }
        });
        return;
    }

    let half_active = 0.5 * (1.0 - gap);
    let r2 = half_active * half_active;
    let inv_ow = gw as f32 / out_w as f32;
    let inv_oh = gh as f32 / out_h as f32;
    let scale_approx = (out_w as f32 / gw as f32).min(out_h as f32 / gh as f32);

    pool::parallel_rows_mut(out_rgba, row_bytes, 16, |y0, dst_chunk| {
        let rows = dst_chunk.len() / row_bytes;
        for ly in 0..rows {
            let y = y0 + ly;
            let fy = (y as f32 + 0.5) * inv_oh;
            let gy = (fy.floor() as usize).min(gh - 1);
            let dy = (fy - (gy as f32 + 0.5)).abs();
            let grow = gy * gw;
            let o_row = &mut dst_chunk[ly * row_bytes..(ly + 1) * row_bytes];

            for (x, px) in o_row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let fx = (x as f32 + 0.5) * inv_ow;
                let gx = (fx.floor() as usize).min(gw - 1);
                let dx = (fx - (gx as f32 + 0.5)).abs();

                let inside = match shape {
                    PixelShape::Square => dx <= half_active && dy <= half_active,
                    PixelShape::Round => dx * dx + dy * dy <= r2,
                    // Exact mathematical diamond (`|dx| + |dy| <= half_active`, BUG-CORE-07 fix!).
                    PixelShape::Diamond => {
                        dx + dy <= half_active || (scale_approx < 1.5 && dx < 0.01 && dy < 0.01)
                    }
                };

                if inside {
                    let gi = grow + gx;
                    px[0] = grid_rgb[gi * 3];
                    px[1] = grid_rgb[gi * 3 + 1];
                    px[2] = grid_rgb[gi * 3 + 2];
                    px[3] = if preserve_alpha {
                        (grid_alpha[gi].clamp(0.0, 1.0) * 255.0).round() as u8
                    } else {
                        255
                    };
                } else {
                    px[0] = paper.r;
                    px[1] = paper.g;
                    px[2] = paper.b;
                    px[3] = if preserve_alpha { 0 } else { 255 };
                }
            }
        }
    });
}

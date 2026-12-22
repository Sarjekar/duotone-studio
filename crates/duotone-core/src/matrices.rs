use std::sync::OnceLock;

/// Generates the recursive Bayer matrix $M_n$ of dimension `dim` in `{2, 4, 8, 16}`
/// with centered normalized thresholds $T_n(i, j) = (M_n(i, j) + 0.5) / n^2$.
pub fn bayer_matrix(dim: usize) -> &'static [f32] {
    static B2: OnceLock<Vec<f32>> = OnceLock::new();
    static B4: OnceLock<Vec<f32>> = OnceLock::new();
    static B8: OnceLock<Vec<f32>> = OnceLock::new();
    static B16: OnceLock<Vec<f32>> = OnceLock::new();

    match dim {
        2 => B2.get_or_init(|| build_bayer_normalized(2)),
        4 => B4.get_or_init(|| build_bayer_normalized(4)),
        16 => B16.get_or_init(|| build_bayer_normalized(16)),
        _ => B8.get_or_init(|| build_bayer_normalized(8)),
    }
}

/// Generates raw integer Bayer indices `0..dim*dim`.
pub fn bayer_raw(dim: usize) -> Vec<u32> {
    let mut m = vec![0u32, 2, 3, 1];
    let mut cur = 2usize;
    while cur < dim {
        let next = cur * 2;
        let mut out = vec![0u32; next * next];
        for y in 0..cur {
            for x in 0..cur {
                let v = m[y * cur + x] * 4;
                out[y * next + x] = v;
                out[y * next + (x + cur)] = v + 2;
                out[(y + cur) * next + x] = v + 3;
                out[(y + cur) * next + (x + cur)] = v + 1;
            }
        }
        m = out;
        cur = next;
    }
    m
}

fn build_bayer_normalized(dim: usize) -> Vec<f32> {
    let raw = bayer_raw(dim);
    let denom = (dim * dim) as f32;
    raw.into_iter().map(|v| (v as f32 + 0.5) / denom).collect()
}

/// Exact classical 45° Halftone Clustered Dot screens (`4×4` and Ulichney `8×8`).
pub fn halftone_matrix(dim: usize) -> &'static [f32] {
    static H4: OnceLock<Vec<f32>> = OnceLock::new();
    static H8: OnceLock<Vec<f32>> = OnceLock::new();

    match dim {
        4 => H4.get_or_init(|| {
            const RAW: [u8; 16] = [12, 5, 6, 13, 4, 0, 1, 7, 11, 3, 2, 8, 15, 10, 9, 14];
            RAW.iter().map(|&v| (v as f32 + 0.5) / 16.0).collect()
        }),
        _ => H8.get_or_init(|| {
            const RAW: [u8; 64] = [
                14, 12, 16, 20, 49, 51, 47, 43, //
                10, 0, 2, 18, 53, 63, 61, 45, //
                8, 6, 4, 22, 55, 57, 59, 41, //
                30, 26, 24, 28, 33, 37, 39, 35, //
                48, 50, 46, 42, 15, 13, 17, 21, //
                52, 62, 60, 44, 11, 1, 3, 19, //
                54, 56, 58, 40, 9, 7, 5, 23, //
                32, 36, 38, 34, 31, 27, 25, 29,
            ];
            RAW.iter().map(|&v| (v as f32 + 0.5) / 64.0).collect()
        }),
    }
}

/// Void-and-Cluster 64×64 Blue Noise threshold array (sigma = 1.9, 2*sigma^2 = 7.22).
pub const BLUE_NOISE_DIM: usize = 64;

pub fn blue_noise_64() -> &'static [f32] {
    static BN: OnceLock<Vec<f32>> = OnceLock::new();
    BN.get_or_init(|| {
        let raw = generate_void_and_cluster(BLUE_NOISE_DIM, 1.9);
        let denom = (BLUE_NOISE_DIM * BLUE_NOISE_DIM) as f32;
        raw.into_iter().map(|v| (v as f32 + 0.5) / denom).collect()
    })
}

/// 100%-original pure-Rust 4-phase Void-and-Cluster generator returning a full
/// permutation of `0..n*n` with toroidal wrap-around Gaussian energy.
pub fn generate_void_and_cluster(n: usize, sigma: f64) -> Vec<u32> {
    let total = n * n;
    let two_sigma2 = 2.0 * sigma * sigma;

    // Precompute toroidal 1D Gaussian weights for fast incremental updates.
    // exp(-(dx^2 + dy^2) / (2*sigma^2)) = exp(-dx^2 / 2s2) * exp(-dy^2 / 2s2).
    let mut g1d = vec![0.0f64; n];
    for (d, slot) in g1d.iter_mut().enumerate() {
        let wrap = d.min(n - d) as f64;
        *slot = (-(wrap * wrap) / two_sigma2).exp();
    }

    // Deterministic initial binary pattern (~10% density), then shuffle cleanly.
    let seed_ones = (total / 10).max(1);
    let mut pattern = vec![0u8; total];
    let mut energy = vec![0.0f64; total];

    let update_energy = |energy: &mut [f64], cx: usize, cy: usize, sign: f64| {
        for y in 0..n {
            let dy = y.abs_diff(cy);
            let wy = g1d[dy] * sign;
            if wy.abs() < 1e-12 {
                continue;
            }
            let row = y * n;
            for x in 0..n {
                let dx = x.abs_diff(cx);
                energy[row + x] += wy * g1d[dx];
            }
        }
    };

    // Place seed points using deterministic xorshift64 with no duplicates.
    let mut state: u64 = 0x517C_C1B7_2722_0A95;
    let mut placed = 0usize;
    while placed < seed_ones {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let idx = (state as usize) % total;
        if pattern[idx] == 0 {
            pattern[idx] = 1;
            update_energy(&mut energy, idx % n, idx / n, 1.0);
            placed += 1;
        }
    }

    // Phase 0: Stabilize initial binary pattern by swapping tightest cluster with largest void.
    for _ in 0..(total * 2) {
        let mut max_e = f64::NEG_INFINITY;
        let mut cluster_idx = 0usize;
        for i in 0..total {
            if pattern[i] == 1 && energy[i] > max_e {
                max_e = energy[i];
                cluster_idx = i;
            }
        }
        // Temporarily remove tightest cluster pixel.
        pattern[cluster_idx] = 0;
        update_energy(&mut energy, cluster_idx % n, cluster_idx / n, -1.0);

        let mut min_e = f64::INFINITY;
        let mut void_idx = 0usize;
        for i in 0..total {
            if pattern[i] == 0 && energy[i] < min_e {
                min_e = energy[i];
                void_idx = i;
            }
        }

        pattern[void_idx] = 1;
        update_energy(&mut energy, void_idx % n, void_idx / n, 1.0);

        if void_idx == cluster_idx {
            break;
        }
    }

    let mut dither_array = vec![0u32; total];
    let initial_pattern = pattern.clone();
    let initial_energy = energy.clone();

    // Phase 1: Assign ranks from (seed_ones - 1) down to 0 by removing tightest cluster.
    let mut rank = seed_ones;
    while rank > 0 {
        let mut max_e = f64::NEG_INFINITY;
        let mut cluster_idx = 0usize;
        for i in 0..total {
            if pattern[i] == 1 && energy[i] > max_e {
                max_e = energy[i];
                cluster_idx = i;
            }
        }
        rank -= 1;
        pattern[cluster_idx] = 0;
        update_energy(&mut energy, cluster_idx % n, cluster_idx / n, -1.0);
        dither_array[cluster_idx] = rank as u32;
    }

    // Restore initial binary pattern and energy for Phase 2.
    pattern = initial_pattern;
    energy = initial_energy;
    let half = total / 2;

    // Phase 2: Assign ranks from seed_ones up to total/2 by inserting into largest void.
    for r in seed_ones..half {
        let mut min_e = f64::INFINITY;
        let mut void_idx = 0usize;
        for i in 0..total {
            if pattern[i] == 0 && energy[i] < min_e {
                min_e = energy[i];
                void_idx = i;
            }
        }
        pattern[void_idx] = 1;
        update_energy(&mut energy, void_idx % n, void_idx / n, 1.0);
        dither_array[void_idx] = r as u32;
    }

    // Phase 3: Invert energy of remaining zeros (equivalent to tracking minority voids of 1s)
    // and assign remaining ranks from total/2 up to total - 1.
    let mut inv_energy = vec![0.0f64; total];
    for (i, &p) in pattern.iter().enumerate() {
        if p == 0 {
            update_energy(&mut inv_energy, i % n, i / n, 1.0);
        }
    }

    for r in half..total {
        let mut max_e = f64::NEG_INFINITY;
        let mut cluster_idx = 0usize;
        for i in 0..total {
            if pattern[i] == 0 && inv_energy[i] > max_e {
                max_e = inv_energy[i];
                cluster_idx = i;
            }
        }
        pattern[cluster_idx] = 1;
        update_energy(&mut inv_energy, cluster_idx % n, cluster_idx / n, -1.0);
        dither_array[cluster_idx] = r as u32;
    }

    dither_array
}

/// Jimenez Interleaved Gradient Noise evaluated strictly in `f64`.
#[inline]
pub fn interleaved_gradient_noise(x: u32, y: u32) -> f32 {
    let inner = (0.067_110_56_f64 * x as f64 + 0.005_837_15_f64 * y as f64).fract();
    (52.982_918_9_f64 * inner).fract() as f32
}

/// Deterministic spatial integer hash white noise in `[0.0, 1.0)`.
#[inline]
pub fn white_noise(x: u32, y: u32, seed: u64) -> f32 {
    let mut z = (x as u64)
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add((y as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9))
        .wrapping_add(seed.wrapping_mul(0x94D0_49BB_1331_11EB));
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    // Use upper 24 bits for uniform float in [0, 1).
    ((z >> 40) as u32) as f32 / (1u32 << 24) as f32
}

/// Generates compact flat pixel indices (`y * w + x`) inside `w × h` in 2D Hilbert curve order
/// using iterative quadrant pruning (skips entire quadrants outside `w × h`, 4× less RAM).
pub fn hilbert_indices(w: usize, h: usize) -> Vec<u32> {
    if w == 0 || h == 0 {
        return Vec::new();
    }
    let side = w.max(h).next_power_of_two();
    let mut out = Vec::with_capacity(w * h);

    // Explicit stack of Hilbert nodes: (x0, y0, size, ax, ay, bx, by)
    // where (ax, ay) is the major orientation vector and (bx, by) is the minor vector.
    // Using signed cell coordinates representing the square corner and step directions:
    struct Frame {
        x: isize,
        y: isize,
        n: usize,
        xi: isize,
        xj: isize,
        yi: isize,
        yj: isize,
    }

    let mut stack = Vec::with_capacity(64);
    stack.push(Frame {
        x: 0,
        y: 0,
        n: side,
        xi: 1,
        xj: 0,
        yi: 0,
        yj: 1,
    });

    let iw = w as isize;
    let ih = h as isize;
    while let Some(f) = stack.pop() {
        let half = f.n / 2;
        if f.n == 1 {
            if f.x >= 0 && f.x < iw && f.y >= 0 && f.y < ih {
                out.push((f.y as usize * w + f.x as usize) as u32);
            }
            continue;
        }
        // Bounding-box prune: compute extent of this square cell.
        let s = (f.n - 1) as isize;
        let dx_a = f.xi * s;
        let dy_a = f.xj * s;
        let dx_b = f.yi * s;
        let dy_b = f.yj * s;
        let min_x = f.x.min(f.x + dx_a).min(f.x + dx_b).min(f.x + dx_a + dx_b);
        let max_x = f.x.max(f.x + dx_a).max(f.x + dx_b).max(f.x + dx_a + dx_b);
        let min_y = f.y.min(f.y + dy_a).min(f.y + dy_b).min(f.y + dy_a + dy_b);
        let max_y = f.y.max(f.y + dy_a).max(f.y + dy_b).max(f.y + dy_a + dy_b);
        if max_x < 0 || min_x >= iw || max_y < 0 || min_y >= ih {
            continue;
        }

        // Standard recursive Hilbert order pushed in reverse onto LIFO stack (q3, q2, q1, q0).
        let h = half as isize;
        // q3: (x + h*(xi + yi) + (h-1)*xi, ... wait: match exact d2xy orientation!)
        // Sub-quadrants matching classic Gilbert/Hilbert traversal:
        // 0: (x, y), swap (xi,xj) <-> (yi,yj)
        // 1: (x + h*yi, y + h*yj), same
        // 2: (x + h*(xi+yi), y + h*(xj+yj)), same
        // 3: (x + (2*h-1)*xi + (h-1)*yi, y + (2*h-1)*xj + (h-1)*yj), negate & swap
        let q0 = Frame {
            x: f.x,
            y: f.y,
            n: half,
            xi: f.yi,
            xj: f.yj,
            yi: f.xi,
            yj: f.xj,
        };
        let q1 = Frame {
            x: f.x + h * f.yi,
            y: f.y + h * f.yj,
            n: half,
            xi: f.xi,
            xj: f.xj,
            yi: f.yi,
            yj: f.yj,
        };
        let q2 = Frame {
            x: f.x + h * (f.xi + f.yi),
            y: f.y + h * (f.xj + f.yj),
            n: half,
            xi: f.xi,
            xj: f.xj,
            yi: f.yi,
            yj: f.yj,
        };
        let q3 = Frame {
            x: f.x + (2 * h - 1) * f.xi + (h - 1) * f.yi,
            y: f.y + (2 * h - 1) * f.xj + (h - 1) * f.yj,
            n: half,
            xi: -f.yi,
            xj: -f.yj,
            yi: -f.xi,
            yj: -f.xj,
        };
        stack.push(q3);
        stack.push(q2);
        stack.push(q1);
        stack.push(q0);
    }
    out
}

/// Generates all `(x, y)` coordinates inside `w × h` in 2D Hilbert curve order.
pub fn hilbert_order(w: usize, h: usize) -> Vec<(usize, usize)> {
    let max_dim = w.max(h).max(1);
    let side = max_dim.next_power_of_two();
    let total = side * side;
    let mut coords = Vec::with_capacity(w * h);

    for d in 0..total {
        let (x, y) = hilbert_d2xy(side, d);
        if x < w && y < h {
            coords.push((x, y));
        }
    }
    coords
}

#[inline]
fn hilbert_d2xy(n: usize, mut d: usize) -> (usize, usize) {
    let mut x = 0usize;
    let mut y = 0usize;
    let mut s = 1usize;
    while s < n {
        let rx = 1 & (d / 2);
        let ry = 1 & (d ^ rx);
        if ry == 0 {
            if rx == 1 {
                x = s - 1 - x;
                y = s - 1 - y;
            }
            std::mem::swap(&mut x, &mut y);
        }
        x += s * rx;
        y += s * ry;
        d /= 4;
        s *= 2;
    }
    (x, y)
}

/// Returns Riemersma normalized exponential decay weights (`q = 16`, ratio `1/16`).
pub fn riemersma_weights() -> &'static [f32; 16] {
    static WEIGHTS: OnceLock<[f32; 16]> = OnceLock::new();
    WEIGHTS.get_or_init(|| {
        let mut w = [0.0f32; 16];
        let mut sum = 0.0f32;
        for (i, slot) in w.iter_mut().enumerate() {
            // index 0 is oldest error, index 15 is most recent error.
            let exp = (15 - i) as f32 / 15.0;
            let val = (1.0f32 / 16.0).powf(exp);
            *slot = val;
            sum += val;
        }
        for slot in &mut w {
            *slot /= sum;
        }
        w
    })
}

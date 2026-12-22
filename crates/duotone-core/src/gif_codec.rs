use crate::color::Rgb;
use std::fs;
use std::path::Path;

/// GIF89a disposal methods.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum GifDisposal {
    #[default]
    Any = 0,
    Keep = 1,
    Background = 2,
    Previous = 3,
}

impl GifDisposal {
    fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Keep,
            2 => Self::Background,
            3 => Self::Previous,
            _ => Self::Any,
        }
    }
}

/// Decoded RGBA8 GIF frame with canvas dimensions & timing.
#[derive(Clone, Debug)]
pub struct GifFrame {
    pub rgba: Vec<u8>,
    /// Display delay in milliseconds (0 ms clamped sensibly to 20 ms).
    pub delay_ms: u32,
    pub disposal: GifDisposal,
}

/// Decoded animated GIF89a container.
#[derive(Clone, Debug)]
pub struct GifAnimation {
    pub width: u32,
    pub height: u32,
    /// `0` = infinite loop, otherwise finite repeat count.
    pub loop_count: u16,
    pub frames: Vec<GifFrame>,
}

/// Encoded frame metadata for pure-Rust GIF verification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GifInspect {
    pub width: u16,
    pub height: u16,
    pub gct_size: usize,
    pub loop_count: Option<u16>,
    pub frame_count: usize,
    pub min_code_sizes: Vec<u8>,
    pub delays_cs: Vec<u16>,
}

/// Inspects binary GIF89a headers, GCT size, loop count, delays, and LZW min code sizes.
pub fn inspect_gif(data: &[u8]) -> Result<GifInspect, String> {
    if data.len() < 13 || (&data[0..6] != b"GIF89a" && &data[0..6] != b"GIF87a") {
        return Err("Not a valid GIF file".into());
    }
    let width = u16::from_le_bytes([data[6], data[7]]);
    let height = u16::from_le_bytes([data[8], data[9]]);
    let packed = data[10];
    let has_gct = (packed & 0x80) != 0;
    let gct_size = if has_gct {
        1usize << ((packed & 0x07) + 1)
    } else {
        0
    };
    let mut pos = 13 + gct_size * 3;
    let mut loop_count = None;
    let mut min_code_sizes = Vec::new();
    let mut delays_cs = Vec::new();
    let mut cur_delay = 10u16;

    while pos < data.len() {
        let intro = data[pos];
        pos += 1;
        match intro {
            0x3B => break,
            0x21 => {
                if pos >= data.len() {
                    break;
                }
                let label = data[pos];
                pos += 1;
                if label == 0xF9 && pos + 5 <= data.len() {
                    let bsize = data[pos] as usize;
                    if bsize >= 4 && pos + 1 + bsize <= data.len() {
                        cur_delay = u16::from_le_bytes([data[pos + 2], data[pos + 3]]);
                    }
                    pos += 1 + bsize;
                    while pos < data.len() && data[pos] != 0 {
                        pos += 1 + data[pos] as usize;
                    }
                    if pos < data.len() {
                        pos += 1;
                    }
                } else if label == 0xFF && pos < data.len() {
                    let mut app = Vec::new();
                    let bsize = data[pos] as usize;
                    pos += 1;
                    if pos + bsize <= data.len() {
                        app.extend_from_slice(&data[pos..pos + bsize]);
                    }
                    pos += bsize;
                    let mut payload = Vec::new();
                    while pos < data.len() && data[pos] != 0 {
                        let s = data[pos] as usize;
                        pos += 1;
                        if pos + s <= data.len() {
                            payload.extend_from_slice(&data[pos..pos + s]);
                        }
                        pos += s;
                    }
                    if pos < data.len() {
                        pos += 1;
                    }
                    if (app == b"NETSCAPE2.0" || app == b"ANIMEXTS1.0") && payload.len() >= 3 {
                        loop_count = Some(u16::from_le_bytes([payload[1], payload[2]]));
                    }
                } else {
                    while pos < data.len() && data[pos] != 0 {
                        pos += 1 + data[pos] as usize;
                    }
                    if pos < data.len() {
                        pos += 1;
                    }
                }
            }
            0x2C => {
                if pos + 9 > data.len() {
                    break;
                }
                let lpacked = data[pos + 8];
                pos += 9;
                if (lpacked & 0x80) != 0 {
                    let lct = 1usize << ((lpacked & 0x07) + 1);
                    pos += lct * 3;
                }
                if pos >= data.len() {
                    break;
                }
                min_code_sizes.push(data[pos]);
                delays_cs.push(cur_delay);
                cur_delay = 10;
                pos += 1;
                while pos < data.len() && data[pos] != 0 {
                    pos += 1 + data[pos] as usize;
                }
                if pos < data.len() {
                    pos += 1;
                }
            }
            _ => break,
        }
    }

    Ok(GifInspect {
        width,
        height,
        gct_size,
        loop_count,
        frame_count: min_code_sizes.len(),
        min_code_sizes,
        delays_cs,
    })
}

/// Pure-Rust GIF89a decoder supporting sub-rects, interlacing, all 4 disposal methods,
/// transparency, variable delays (0 ms clamped to 20 ms), and loop counts.
pub fn decode_gif(data: &[u8]) -> Result<GifAnimation, String> {
    if data.len() < 13 || (&data[0..6] != b"GIF89a" && &data[0..6] != b"GIF87a") {
        return Err("Invalid GIF signature".into());
    }
    let width = u16::from_le_bytes([data[6], data[7]]) as usize;
    let height = u16::from_le_bytes([data[8], data[9]]) as usize;
    if width == 0 || height == 0 {
        return Err("GIF canvas dimensions cannot be zero".into());
    }
    let packed = data[10];
    let has_gct = (packed & 0x80) != 0;
    let gct_len = if has_gct {
        1usize << ((packed & 0x07) + 1)
    } else {
        0
    };
    let bg_index = data[11] as usize;
    let mut pos = 13usize;

    let mut gct = vec![Rgb::BLACK; gct_len];
    if has_gct {
        if pos + gct_len * 3 > data.len() {
            return Err("Truncated GIF global color table".into());
        }
        for slot in &mut gct {
            *slot = Rgb::new(data[pos], data[pos + 1], data[pos + 2]);
            pos += 3;
        }
    }

    let canvas_len = width * height * 4;
    let mut canvas = vec![0u8; canvas_len];
    let mut prev_canvas = canvas.clone();
    let mut loop_count = 0u16;
    let mut frames = Vec::new();

    // Graphics Control Extension state for next frame.
    let mut disposal = GifDisposal::Any;
    let mut transparent_idx: Option<u8> = None;
    let mut delay_ms = 100u32;

    while pos < data.len() {
        let intro = data[pos];
        pos += 1;
        match intro {
            0x3B => break, // Trailer.
            0x21 => {
                if pos >= data.len() {
                    break;
                }
                let label = data[pos];
                pos += 1;
                match label {
                    0xF9 => {
                        // Graphic Control Extension.
                        if pos >= data.len() {
                            break;
                        }
                        let bsize = data[pos] as usize;
                        pos += 1;
                        if bsize >= 4 && pos + bsize <= data.len() {
                            let flags = data[pos];
                            disposal = GifDisposal::from_u8((flags >> 2) & 0x07);
                            let has_trans = (flags & 0x01) != 0;
                            let cs = u16::from_le_bytes([data[pos + 1], data[pos + 2]]);
                            delay_ms = if cs == 0 { 20 } else { (cs as u32) * 10 };
                            transparent_idx = if has_trans { Some(data[pos + 3]) } else { None };
                        }
                        pos += bsize;
                        skip_subblocks(data, &mut pos);
                    }
                    0xFF => {
                        // Application Extension (NETSCAPE2.0 loop count).
                        if pos >= data.len() {
                            break;
                        }
                        let bsize = data[pos] as usize;
                        pos += 1;
                        let app_id = if pos + bsize <= data.len() {
                            &data[pos..pos + bsize]
                        } else {
                            &[]
                        };
                        pos += bsize;
                        let payload = read_subblocks(data, &mut pos)?;
                        if (app_id == b"NETSCAPE2.0" || app_id == b"ANIMEXTS1.0")
                            && payload.len() >= 3
                            && payload[0] == 1
                        {
                            loop_count = u16::from_le_bytes([payload[1], payload[2]]);
                        }
                    }
                    _ => {
                        skip_subblocks(data, &mut pos);
                    }
                }
            }
            0x2C => {
                // Image Descriptor.
                if pos + 9 > data.len() {
                    return Err("Truncated GIF image descriptor".into());
                }
                let left = u16::from_le_bytes([data[pos], data[pos + 1]]) as usize;
                let top = u16::from_le_bytes([data[pos + 2], data[pos + 3]]) as usize;
                let fw = u16::from_le_bytes([data[pos + 4], data[pos + 5]]) as usize;
                let fh = u16::from_le_bytes([data[pos + 6], data[pos + 7]]) as usize;
                let lpacked = data[pos + 8];
                pos += 9;

                let has_lct = (lpacked & 0x80) != 0;
                let interlaced = (lpacked & 0x40) != 0;
                let table = if has_lct {
                    let lct_len = 1usize << ((lpacked & 0x07) + 1);
                    if pos + lct_len * 3 > data.len() {
                        return Err("Truncated GIF local color table".into());
                    }
                    let mut lct = Vec::with_capacity(lct_len);
                    for _ in 0..lct_len {
                        lct.push(Rgb::new(data[pos], data[pos + 1], data[pos + 2]));
                        pos += 3;
                    }
                    lct
                } else {
                    gct.clone()
                };

                if pos >= data.len() {
                    return Err("Missing GIF LZW minimum code size".into());
                }
                let min_code_size = data[pos];
                pos += 1;
                let lzw_data = read_subblocks(data, &mut pos)?;

                if fw > 0 && fh > 0 && !table.is_empty() {
                    let expected = fw.saturating_mul(fh);
                    let pixels = lzw_decode(&lzw_data, min_code_size, expected)?;

                    // Save previous canvas snapshot if disposal requests Previous.
                    if disposal == GifDisposal::Previous {
                        prev_canvas.copy_from_slice(&canvas);
                    }

                    // Composite frame onto canvas (handling interlacing).
                    for src_y in 0..fh {
                        let dy = if interlaced {
                            deinterlace_row(src_y, fh)
                        } else {
                            src_y
                        };
                        let cy = top + dy;
                        if cy >= height {
                            continue;
                        }
                        for dx in 0..fw {
                            let cx = left + dx;
                            if cx >= width {
                                continue;
                            }
                            let si = src_y * fw + dx;
                            if si >= pixels.len() {
                                break;
                            }
                            let idx = pixels[si];
                            if Some(idx) == transparent_idx {
                                continue;
                            }
                            let c = table[(idx as usize).min(table.len() - 1)];
                            let oi = (cy * width + cx) * 4;
                            canvas[oi] = c.r;
                            canvas[oi + 1] = c.g;
                            canvas[oi + 2] = c.b;
                            canvas[oi + 3] = 255;
                        }
                    }

                    frames.push(GifFrame {
                        rgba: canvas.clone(),
                        delay_ms,
                        disposal,
                    });

                    // Apply disposal method for subsequent frames.
                    match disposal {
                        GifDisposal::Background => {
                            let clear_rgba = if transparent_idx.is_some() {
                                [0u8, 0, 0, 0]
                            } else if let Some(&bg) = gct.get(bg_index) {
                                [bg.r, bg.g, bg.b, 255]
                            } else {
                                [0u8, 0, 0, 0]
                            };
                            for dy in 0..fh {
                                let cy = top + dy;
                                if cy >= height {
                                    continue;
                                }
                                for dx in 0..fw {
                                    let cx = left + dx;
                                    if cx >= width {
                                        continue;
                                    }
                                    let oi = (cy * width + cx) * 4;
                                    canvas[oi..oi + 4].copy_from_slice(&clear_rgba);
                                }
                            }
                        }
                        GifDisposal::Previous => {
                            canvas.copy_from_slice(&prev_canvas);
                        }
                        GifDisposal::Any | GifDisposal::Keep => {}
                    }
                }

                // Reset GCE for next frame.
                disposal = GifDisposal::Any;
                transparent_idx = None;
                delay_ms = 100;
            }
            _ => {
                // Unknown block; stop gracefully if we already decoded frames.
                if !frames.is_empty() {
                    break;
                }
                return Err(format!("Unexpected GIF introducer byte: 0x{intro:02X}"));
            }
        }
    }

    if frames.is_empty() {
        return Err("GIF contains no decodable frames".into());
    }

    Ok(GifAnimation {
        width: width as u32,
        height: height as u32,
        loop_count,
        frames,
    })
}

fn deinterlace_row(row: usize, height: usize) -> usize {
    let p0 = height.div_ceil(8);
    let p1 = height.saturating_sub(4).div_ceil(8);
    let p2 = height.saturating_sub(2).div_ceil(4);
    if row < p0 {
        row * 8
    } else if row < p0 + p1 {
        (row - p0) * 8 + 4
    } else if row < p0 + p1 + p2 {
        (row - p0 - p1) * 4 + 2
    } else {
        (row - p0 - p1 - p2) * 2 + 1
    }
}

fn skip_subblocks(data: &[u8], pos: &mut usize) {
    while *pos < data.len() {
        let len = data[*pos] as usize;
        *pos += 1;
        if len == 0 {
            break;
        }
        *pos = (*pos + len).min(data.len());
    }
}

fn read_subblocks(data: &[u8], pos: &mut usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    while *pos < data.len() {
        let len = data[*pos] as usize;
        *pos += 1;
        if len == 0 {
            return Ok(out);
        }
        if *pos + len > data.len() {
            // Gracefully accept truncated trailing sub-block data.
            out.extend_from_slice(&data[*pos..]);
            *pos = data.len();
            return Ok(out);
        }
        out.extend_from_slice(&data[*pos..*pos + len]);
        *pos += len;
    }
    Ok(out)
}

/// Pure-Rust GIF LZW decoder.
pub fn lzw_decode(
    data: &[u8],
    min_code_size: u8,
    expected_pixels: usize,
) -> Result<Vec<u8>, String> {
    if !(2..=12).contains(&min_code_size) {
        return Err(format!(
            "Unsupported GIF LZW min code size: {min_code_size}"
        ));
    }
    let clear_code = 1u32 << min_code_size;
    let eoi_code = clear_code + 1;

    let mut bit_buf = 0u64;
    let mut bit_len = 0u32;
    let mut byte_pos = 0usize;

    let mut read_code = |width: u32| -> Option<u32> {
        while bit_len < width {
            if byte_pos >= data.len() {
                return None;
            }
            bit_buf |= (data[byte_pos] as u64) << bit_len;
            bit_len += 8;
            byte_pos += 1;
        }
        let code = (bit_buf & ((1u64 << width) - 1)) as u32;
        bit_buf >>= width;
        bit_len -= width;
        Some(code)
    };

    let mut code_size = (min_code_size + 1) as u32;
    let mut next_code = eoi_code + 1;
    let mut prefix: Vec<u16> = vec![0; 4096];
    let mut suffix: Vec<u8> = vec![0; 4096];
    let mut first_byte: Vec<u8> = vec![0; 4096];
    for i in 0..clear_code as usize {
        suffix[i] = i as u8;
        first_byte[i] = i as u8;
    }

    let mut out = Vec::with_capacity(expected_pixels);
    let mut stack = Vec::with_capacity(4096);
    let mut prev_code: Option<u32> = None;

    while let Some(code) = read_code(code_size) {
        if code == clear_code {
            code_size = (min_code_size + 1) as u32;
            next_code = eoi_code + 1;
            prev_code = None;
            continue;
        }
        if code == eoi_code {
            break;
        }

        let in_code = code;
        stack.clear();

        if code < next_code {
            let mut cur = code as usize;
            while cur >= clear_code as usize {
                stack.push(suffix[cur]);
                cur = prefix[cur] as usize;
            }
            stack.push(suffix[cur]);
            let first = *stack.last().unwrap_or(&0);
            for &b in stack.iter().rev() {
                if out.len() < expected_pixels {
                    out.push(b);
                }
            }
            if let Some(pc) = prev_code
                && next_code < 4096
            {
                let ni = next_code as usize;
                prefix[ni] = pc as u16;
                suffix[ni] = first;
                first_byte[ni] = first_byte[pc as usize];
                next_code += 1;
                if next_code == (1u32 << code_size) && code_size < 12 {
                    code_size += 1;
                }
            }
        } else if code == next_code
            && let Some(pc) = prev_code
        {
            let first = first_byte[pc as usize];
            stack.push(first);
            let mut cur = pc as usize;
            while cur >= clear_code as usize {
                stack.push(suffix[cur]);
                cur = prefix[cur] as usize;
            }
            stack.push(suffix[cur]);
            for &b in stack.iter().rev() {
                if out.len() < expected_pixels {
                    out.push(b);
                }
            }
            if next_code < 4096 {
                let ni = next_code as usize;
                prefix[ni] = pc as u16;
                suffix[ni] = first;
                first_byte[ni] = first;
                next_code += 1;
                if next_code == (1u32 << code_size) && code_size < 12 {
                    code_size += 1;
                }
            }
        } else {
            break;
        }

        prev_code = Some(in_code);
        if out.len() >= expected_pixels {
            break;
        }
    }

    while out.len() < expected_pixels {
        out.push(0);
    }
    Ok(out)
}

/// Lossless pure-Rust GIF89a LZW encoder.
/// Strictly enforces **`LZW Minimum Code Size >= 2`** (so 2-color GCT uses `min_code_size = 2`,
/// Clear = 4, EOI = 5, initial width = 3 bits) for universal Windows & browser compatibility.
pub fn encode_gif(
    width: u16,
    height: u16,
    palette: &[Rgb],
    loop_count: u16,
    frames: &[(&[u8], u16)], // (indices, delay_centiseconds)
) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 {
        return Err("GIF dimensions must be non-zero".into());
    }
    if palette.is_empty() || palette.len() > 256 {
        return Err("GIF palette must have 1..=256 colors".into());
    }
    if frames.is_empty() {
        return Err("GIF must have at least one frame".into());
    }

    // Color table size is smallest power of 2 >= palette.len() (minimum 2).
    let gct_len = palette.len().max(2).next_power_of_two();
    let gct_bits = gct_len.trailing_zeros() as u8; // 1..=8
    // Strictly enforce GIF spec: LZW minimum code size >= 2.
    let min_code_size = gct_bits.max(2);

    let mut out =
        Vec::with_capacity(64 + frames.len() * ((width as usize) * (height as usize) / 4));
    out.extend_from_slice(b"GIF89a");
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    // Packed: GCT flag (0x80) | color resolution | size of GCT (gct_bits - 1).
    let packed = 0x80 | (((gct_bits - 1) & 7) << 4) | ((gct_bits - 1) & 7);
    out.push(packed);
    out.push(0); // Background color index.
    out.push(0); // Pixel aspect ratio.

    for i in 0..gct_len {
        let c = palette
            .get(i)
            .copied()
            .unwrap_or(palette[palette.len() - 1]);
        out.push(c.r);
        out.push(c.g);
        out.push(c.b);
    }

    // NETSCAPE2.0 looping extension for animated GIFs.
    if frames.len() > 1 {
        out.extend_from_slice(&[
            0x21, 0xFF, 0x0B, b'N', b'E', b'T', b'S', b'C', b'A', b'P', b'E', b'2', b'.', b'0',
            0x03, 0x01,
        ]);
        out.extend_from_slice(&loop_count.to_le_bytes());
        out.push(0x00);
    }

    let expected = (width as usize) * (height as usize);
    let mut lzw = LzwEncoder::new();
    for &(indices, delay_cs) in frames {
        if indices.len() != expected {
            return Err(format!(
                "GIF frame index mismatch: got {}, expected {}",
                indices.len(),
                expected
            ));
        }

        // Graphic Control Extension (disposal = Keep, delay in 1/100 s).
        out.extend_from_slice(&[0x21, 0xF9, 0x04, 0x04]);
        out.extend_from_slice(&delay_cs.to_le_bytes());
        out.push(0x00); // transparent index (unused)
        out.push(0x00); // terminator

        // Image Descriptor.
        out.push(0x2C);
        out.extend_from_slice(&0u16.to_le_bytes()); // left
        out.extend_from_slice(&0u16.to_le_bytes()); // top
        out.extend_from_slice(&width.to_le_bytes());
        out.extend_from_slice(&height.to_le_bytes());
        out.push(0x00); // no LCT, not interlaced

        out.push(min_code_size);
        let compressed = lzw.encode(indices, min_code_size);
        for chunk in compressed.chunks(255) {
            out.push(chunk.len() as u8);
            out.extend_from_slice(chunk);
        }
        out.push(0x00); // block terminator
    }

    out.push(0x3B); // GIF trailer
    Ok(out)
}

/// Reusable open-addressed LZW encoder avoiding per-frame table allocation.
#[derive(Debug)]
pub struct LzwEncoder {
    keys: Vec<u32>,
    vals: Vec<u16>,
    out: Vec<u8>,
}

impl Default for LzwEncoder {
    fn default() -> Self {
        Self::new()
    }
}

impl LzwEncoder {
    const TABLE_SIZE: usize = 8192;

    pub fn new() -> Self {
        Self {
            keys: vec![u32::MAX; Self::TABLE_SIZE],
            vals: vec![0u16; Self::TABLE_SIZE],
            out: Vec::new(),
        }
    }

    pub fn encode(&mut self, indices: &[u8], min_code_size: u8) -> &[u8] {
        let min_code_size = min_code_size.max(2);
        let clear_code = 1u32 << min_code_size;
        let eoi_code = clear_code + 1;
        let init_width = (min_code_size + 1) as u32;

        self.keys.fill(u32::MAX);
        self.out.clear();
        let target_cap = indices.len() / 2 + 16;
        if self.out.capacity() < target_cap {
            self.out.reserve(target_cap - self.out.capacity());
        }

        let mut bit_buf = 0u64;
        let mut bit_len = 0u32;
        let out = &mut self.out;
        let mut emit = |code: u32, width: u32| {
            bit_buf |= (code as u64) << bit_len;
            bit_len += width;
            while bit_len >= 8 {
                out.push((bit_buf & 0xFF) as u8);
                bit_buf >>= 8;
                bit_len -= 8;
            }
        };

        let mask = Self::TABLE_SIZE - 1;
        let mut code_size = init_width;
        let mut next_code = eoi_code + 1;

        emit(clear_code, code_size);

        if !indices.is_empty() {
            let mut prefix = indices[0] as u32;
            for &sym in &indices[1..] {
                let k = (prefix << 8) | (sym as u32);
                let mut slot = ((k.wrapping_mul(0x9E37_79B1)) >> 19) as usize & mask;
                let mut found = None;
                while self.keys[slot] != u32::MAX {
                    if self.keys[slot] == k {
                        found = Some(self.vals[slot] as u32);
                        break;
                    }
                    slot = (slot + 1) & mask;
                }

                if let Some(code) = found {
                    prefix = code;
                } else {
                    emit(prefix, code_size);
                    if next_code < 4096 {
                        self.keys[slot] = k;
                        self.vals[slot] = next_code as u16;
                        if next_code == (1u32 << code_size) && code_size < 12 {
                            code_size += 1;
                        }
                        next_code += 1;
                    } else {
                        emit(clear_code, code_size);
                        self.keys.fill(u32::MAX);
                        code_size = init_width;
                        next_code = eoi_code + 1;
                    }
                    prefix = sym as u32;
                }
            }
            emit(prefix, code_size);
        }

        emit(eoi_code, code_size);
        if bit_len > 0 {
            out.push((bit_buf & 0xFF) as u8);
        }
        &self.out
    }
}

/// Fast pure-Rust LZW encoder with open-addressed hash table.
pub fn lzw_encode(indices: &[u8], min_code_size: u8) -> Vec<u8> {
    let mut enc = LzwEncoder::new();
    enc.encode(indices, min_code_size).to_vec()
}

/// Builds a single deterministic Global Color Table for RGB Per-Channel animated GIFs
/// (`levels^3` exact entries when `levels <= 6`, otherwise a uniform 6×6×6 cube = 216 colors
/// plus 40 neutral grayscale steps = 256 colors) so ALL frames share one exact palette (`BUG-CORE-02`).
pub fn build_rgb_global_palette(levels: u8) -> Vec<Rgb> {
    let lv = levels.clamp(2, 16) as usize;
    if lv <= 6 {
        let max = (lv - 1) as f32;
        let mut pal = Vec::with_capacity(lv * lv * lv);
        for r in 0..lv {
            let rv = ((r as f32 / max) * 255.0).round() as u8;
            for g in 0..lv {
                let gv = ((g as f32 / max) * 255.0).round() as u8;
                for b in 0..lv {
                    let bv = ((b as f32 / max) * 255.0).round() as u8;
                    pal.push(Rgb::new(rv, gv, bv));
                }
            }
        }
        pal
    } else {
        // Uniform 6×6×6 color cube (216 colors) + 40-step grayscale ramp (256 total).
        let mut pal = Vec::with_capacity(256);
        for r in 0..6usize {
            let rv = (r * 51) as u8;
            for g in 0..6usize {
                let gv = (g * 51) as u8;
                for b in 0..6usize {
                    let bv = (b * 51) as u8;
                    pal.push(Rgb::new(rv, gv, bv));
                }
            }
        }
        for i in 0..40usize {
            let v = ((i * 255) / 39) as u8;
            pal.push(Rgb::new(v, v, v));
        }
        pal
    }
}

/// Maps an RGBA8 frame directly onto `build_rgb_global_palette(levels)` in O(1) per pixel.
pub fn map_rgba_to_rgb_global_palette(rgba: &[u8], levels: u8) -> Vec<u8> {
    let lv = levels.clamp(2, 16) as usize;
    let eff = if lv <= 6 { lv } else { 6 };
    let mut out = Vec::with_capacity(rgba.len() / 4);
    for px in rgba.as_chunks::<4>().0 {
        let ri = ((px[0] as usize * (eff - 1) + 127) / 255).min(eff - 1);
        let gi = ((px[1] as usize * (eff - 1) + 127) / 255).min(eff - 1);
        let bi = ((px[2] as usize * (eff - 1) + 127) / 255).min(eff - 1);
        out.push(((ri * eff + gi) * eff + bi) as u8);
    }
    out
}

/// Builds a compact median/popularity palette (up to `max_colors`) for RGB animated GIFs.
pub fn quantize_rgb_palette_exact(rgb_pixels: &[u8], max_colors: usize) -> (Vec<Rgb>, Vec<u8>) {
    use std::collections::HashMap;
    let mut counts: HashMap<u32, usize> = HashMap::new();
    for px in rgb_pixels.as_chunks::<4>().0 {
        let key = ((px[0] as u32) << 16) | ((px[1] as u32) << 8) | (px[2] as u32);
        *counts.entry(key).or_insert(0) += 1;
    }

    let mut entries: Vec<(u32, usize)> = counts.into_iter().collect();
    entries.sort_by_key(|a| std::cmp::Reverse(a.1));
    entries.truncate(max_colors.clamp(2, 256));

    let palette: Vec<Rgb> = entries
        .iter()
        .map(|&(k, _)| Rgb::new((k >> 16) as u8, (k >> 8) as u8, k as u8))
        .collect();

    let mut map: HashMap<u32, u8> = HashMap::with_capacity(palette.len());
    for (i, &c) in palette.iter().enumerate() {
        let key = ((c.r as u32) << 16) | ((c.g as u32) << 8) | (c.b as u32);
        map.insert(key, i as u8);
    }

    let mut indices = Vec::with_capacity(rgb_pixels.len() / 4);
    for px in rgb_pixels.as_chunks::<4>().0 {
        let key = ((px[0] as u32) << 16) | ((px[1] as u32) << 8) | (px[2] as u32);
        if let Some(&idx) = map.get(&key) {
            indices.push(idx);
        } else {
            // Nearest Euclidean match fallback.
            let mut best = 0u8;
            let mut best_d = i32::MAX;
            for (i, &c) in palette.iter().enumerate() {
                let dr = px[0] as i32 - c.r as i32;
                let dg = px[1] as i32 - c.g as i32;
                let db = px[2] as i32 - c.b as i32;
                let d = dr * dr + dg * dg + db * db;
                if d < best_d {
                    best_d = d;
                    best = i as u8;
                }
            }
            indices.push(best);
        }
    }

    (palette, indices)
}

pub fn write_gif_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("Failed creating output dir: {e}"))?;
    }
    fs::write(path, bytes).map_err(|e| format!("Failed writing GIF '{}': {e}", path.display()))
}

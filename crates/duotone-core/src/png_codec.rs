use crate::color::Rgb;
use std::fs;
use std::path::Path;

const PNG_SIGNATURE: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

/// PNG color metadata summary used for verification tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PngHeader {
    pub width: u32,
    pub height: u32,
    pub bit_depth: u8,
    pub color_type: u8,
}

/// Computes standard IEEE 802.3 CRC-32 using a compile-time 256-entry lookup table (~8× faster).
pub fn crc32(data: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut t = [0u32; 256];
        let mut i = 0;
        while i < 256 {
            let mut c = i as u32;
            let mut j = 0;
            while j < 8 {
                if (c & 1) != 0 {
                    c = (c >> 1) ^ 0xEDB8_8320;
                } else {
                    c >>= 1;
                }
                j += 1;
            }
            t[i] = c;
            i += 1;
        }
        t
    };

    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc = TABLE[((crc ^ byte as u32) & 0xFF) as usize] ^ (crc >> 8);
    }
    !crc
}

/// Computes RFC 1950 Adler-32 checksum.
pub fn adler32(data: &[u8]) -> u32 {
    const MOD_ADLER: u32 = 65_521;
    let mut s1 = 1u32;
    let mut s2 = 0u32;
    for chunk in data.chunks(5552) {
        for &b in chunk {
            s1 += b as u32;
            s2 += s1;
        }
        s1 %= MOD_ADLER;
        s2 %= MOD_ADLER;
    }
    (s2 << 16) | s1
}

/// Encodes a strict lossless indexed `PLTE` PNG (`1-bit` for <=2 colors, `2-bit` for <=4,
/// `4-bit` for <=16, `8-bit` for <=256).
pub fn encode_indexed_png(
    width: u32,
    height: u32,
    palette: &[Rgb],
    indices: &[u8],
) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 {
        return Err("PNG dimensions must be non-zero".into());
    }
    if palette.is_empty() || palette.len() > 256 {
        return Err("PNG palette must contain 1..=256 colors".into());
    }
    let expected = (width as usize) * (height as usize);
    if indices.len() != expected {
        return Err(format!(
            "PNG index length mismatch: got {}, expected {}",
            indices.len(),
            expected
        ));
    }

    let bit_depth: u8 = if palette.len() <= 2 {
        1
    } else if palette.len() <= 4 {
        2
    } else if palette.len() <= 16 {
        4
    } else {
        8
    };

    let w = width as usize;
    let h = height as usize;
    let row_bytes = (w * bit_depth as usize).div_ceil(8);
    let mut raw = Vec::with_capacity((row_bytes + 1) * h);

    for y in 0..h {
        raw.push(0u8); // Filter None (best for crisp dither bit-patterns).
        let src = &indices[y * w..(y + 1) * w];
        match bit_depth {
            1 => {
                let (chunks, rem) = src.as_chunks::<8>();
                for c in chunks {
                    raw.push(
                        ((c[0] & 1) << 7)
                            | ((c[1] & 1) << 6)
                            | ((c[2] & 1) << 5)
                            | ((c[3] & 1) << 4)
                            | ((c[4] & 1) << 3)
                            | ((c[5] & 1) << 2)
                            | ((c[6] & 1) << 1)
                            | (c[7] & 1),
                    );
                }
                if !rem.is_empty() {
                    let mut cur = 0u8;
                    for (i, &idx) in rem.iter().enumerate() {
                        cur |= (idx & 1) << (7 - i);
                    }
                    raw.push(cur);
                }
            }
            2 => {
                let (chunks, rem) = src.as_chunks::<4>();
                for c in chunks {
                    raw.push(
                        ((c[0] & 3) << 6) | ((c[1] & 3) << 4) | ((c[2] & 3) << 2) | (c[3] & 3),
                    );
                }
                if !rem.is_empty() {
                    let mut cur = 0u8;
                    for (i, &idx) in rem.iter().enumerate() {
                        cur |= (idx & 3) << (6 - i * 2);
                    }
                    raw.push(cur);
                }
            }
            4 => {
                let (chunks, rem) = src.as_chunks::<2>();
                for c in chunks {
                    raw.push(((c[0] & 0x0F) << 4) | (c[1] & 0x0F));
                }
                if let Some(&last) = rem.first() {
                    raw.push((last & 0x0F) << 4);
                }
            }
            _ => raw.extend_from_slice(src),
        }
    }

    let mut plte = Vec::with_capacity(palette.len() * 3);
    for c in palette {
        plte.push(c.r);
        plte.push(c.g);
        plte.push(c.b);
    }

    let mut out = Vec::with_capacity(raw.len() / 2 + 128);
    out.extend_from_slice(&PNG_SIGNATURE);

    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = bit_depth;
    ihdr[9] = 3; // Indexed color (PLTE)
    ihdr[10] = 0;
    ihdr[11] = 0;
    ihdr[12] = 0;
    write_chunk(&mut out, b"IHDR", &ihdr);
    write_chunk(&mut out, b"PLTE", &plte);

    let zdata = zlib_compress(&raw);
    write_chunk(&mut out, b"IDAT", &zdata);
    write_chunk(&mut out, b"IEND", &[]);
    Ok(out)
}

/// Encodes a lossless 24-bit RGB PNG (ignoring alpha).
pub fn encode_rgb_png(width: u32, height: u32, rgb: &[u8]) -> Result<Vec<u8>, String> {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || rgb.len() != w * h * 3 {
        return Err("Invalid RGB PNG buffer dimensions".into());
    }

    let mut raw = Vec::with_capacity((w * 3 + 1) * h);
    for y in 0..h {
        let row = &rgb[y * w * 3..(y + 1) * w * 3];
        raw.push(1u8); // Sub filter for smooth compression on RGB data.
        for i in 0..row.len() {
            let left = if i >= 3 { row[i - 3] } else { 0 };
            raw.push(row[i].wrapping_sub(left));
        }
    }

    let mut out = Vec::with_capacity(raw.len() / 2 + 64);
    out.extend_from_slice(&PNG_SIGNATURE);
    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8;
    ihdr[9] = 2; // Truecolor RGB
    write_chunk(&mut out, b"IHDR", &ihdr);
    write_chunk(&mut out, b"IDAT", &zlib_compress(&raw));
    write_chunk(&mut out, b"IEND", &[]);
    Ok(out)
}

/// Encodes a lossless 32-bit RGBA PNG.
pub fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || rgba.len() != w * h * 4 {
        return Err("Invalid RGBA PNG buffer dimensions".into());
    }

    let mut raw = Vec::with_capacity((w * 4 + 1) * h);
    for y in 0..h {
        let row = &rgba[y * w * 4..(y + 1) * w * 4];
        raw.push(1u8); // Sub filter.
        for i in 0..row.len() {
            let left = if i >= 4 { row[i - 4] } else { 0 };
            raw.push(row[i].wrapping_sub(left));
        }
    }

    let mut out = Vec::with_capacity(raw.len() / 2 + 64);
    out.extend_from_slice(&PNG_SIGNATURE);
    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8;
    ihdr[9] = 6; // Truecolor RGBA
    write_chunk(&mut out, b"IHDR", &ihdr);
    write_chunk(&mut out, b"IDAT", &zlib_compress(&raw));
    write_chunk(&mut out, b"IEND", &[]);
    Ok(out)
}

/// Encodes RGBA8 as RGB24 PNG if opaque, or RGBA PNG when `preserve_alpha` is true.
pub fn encode_rgba_auto_png(
    width: u32,
    height: u32,
    rgba: &[u8],
    preserve_alpha: bool,
) -> Result<Vec<u8>, String> {
    if preserve_alpha {
        encode_rgba_png(width, height, rgba)
    } else {
        let mut rgb = Vec::with_capacity((width as usize) * (height as usize) * 3);
        for px in rgba.as_chunks::<4>().0 {
            rgb.push(px[0]);
            rgb.push(px[1]);
            rgb.push(px[2]);
        }
        encode_rgb_png(width, height, &rgb)
    }
}

pub fn write_png_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("Failed creating output dir: {e}"))?;
    }
    fs::write(path, bytes).map_err(|e| format!("Failed writing PNG '{}': {e}", path.display()))
}

/// Reads the IHDR metadata header from a PNG buffer.
pub fn parse_png_header(data: &[u8]) -> Result<PngHeader, String> {
    if data.len() < 33 || data[0..8] != PNG_SIGNATURE {
        return Err("Not a valid PNG file".into());
    }
    let len = u32::from_be_bytes([data[8], data[9], data[10], data[11]]) as usize;
    if &data[12..16] != b"IHDR" || len < 13 || data.len() < 16 + len + 4 {
        return Err("Missing or malformed PNG IHDR chunk".into());
    }
    let ihdr = &data[16..16 + 13];
    Ok(PngHeader {
        width: u32::from_be_bytes([ihdr[0], ihdr[1], ihdr[2], ihdr[3]]),
        height: u32::from_be_bytes([ihdr[4], ihdr[5], ihdr[6], ihdr[7]]),
        bit_depth: ihdr[8],
        color_type: ihdr[9],
    })
}

fn write_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

// =========================================================================
// RFC 1950 / RFC 1951 Pure-Rust Zlib + Deflate (Hash-chain LZ77 + Fixed Huffman)
// =========================================================================

pub fn zlib_compress(input: &[u8]) -> Vec<u8> {
    let mut deflated = deflate_fixed_lz77(input);
    // Fall back to stored blocks if incompressible.
    if deflated.len() >= input.len() + 12 {
        deflated = deflate_stored(input);
    }

    let mut out = Vec::with_capacity(deflated.len() + 6);
    // Zlib header: CMF = 0x78 (deflate, 32K window), FLG = 0x9C (default, FCHECK valid).
    out.push(0x78);
    out.push(0x9C);
    out.extend_from_slice(&deflated);
    out.extend_from_slice(&adler32(input).to_be_bytes());
    out
}

fn deflate_stored(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len() + (input.len() / 65535 + 1) * 5 + 5);
    if input.is_empty() {
        out.extend_from_slice(&[0x01, 0x00, 0x00, 0xFF, 0xFF]);
        return out;
    }
    let mut pos = 0usize;
    while pos < input.len() {
        let len = (input.len() - pos).min(65_535);
        let is_final = pos + len == input.len();
        out.push(if is_final { 0x01 } else { 0x00 });
        let l = len as u16;
        out.extend_from_slice(&l.to_le_bytes());
        out.extend_from_slice(&(!l).to_le_bytes());
        out.extend_from_slice(&input[pos..pos + len]);
        pos += len;
    }
    out
}

struct BitWriter {
    bytes: Vec<u8>,
    bit_buf: u64,
    bit_len: u32,
}

const FIXED_LIT_CODES: [(u16, u8); 288] = {
    let mut table = [(0u16, 0u8); 288];
    let mut sym = 0usize;
    while sym < 288 {
        let (code, bits): (u16, u8) = if sym <= 143 {
            (0x30 + sym as u16, 8)
        } else if sym <= 255 {
            (0x190 + (sym - 144) as u16, 9)
        } else if sym <= 279 {
            ((sym - 256) as u16, 7)
        } else {
            (0xC0 + (sym - 280) as u16, 8)
        };
        let mut rev = 0u16;
        let mut c = code;
        let mut b = 0u8;
        while b < bits {
            rev = (rev << 1) | (c & 1);
            c >>= 1;
            b += 1;
        }
        table[sym] = (rev, bits);
        sym += 1;
    }
    table
};

const FIXED_DIST_CODES: [u16; 32] = {
    let mut table = [0u16; 32];
    let mut i = 0usize;
    while i < 32 {
        let mut rev = 0u16;
        let mut c = i as u16;
        let mut b = 0u8;
        while b < 5 {
            rev = (rev << 1) | (c & 1);
            c >>= 1;
            b += 1;
        }
        table[i] = rev;
        i += 1;
    }
    table
};

impl BitWriter {
    fn new(cap: usize) -> Self {
        Self {
            bytes: Vec::with_capacity(cap),
            bit_buf: 0,
            bit_len: 0,
        }
    }

    #[inline(always)]
    fn write_bits_lsb(&mut self, val: u32, count: u32) {
        self.bit_buf |= (val as u64) << self.bit_len;
        self.bit_len += count;
        while self.bit_len >= 8 {
            self.bytes.push((self.bit_buf & 0xFF) as u8);
            self.bit_buf >>= 8;
            self.bit_len -= 8;
        }
    }

    #[inline(always)]
    fn write_fixed_lit(&mut self, sym: u32) {
        let (rev, bits) = FIXED_LIT_CODES[sym as usize];
        self.write_bits_lsb(rev as u32, bits as u32);
    }

    fn write_match(&mut self, length: usize, distance: usize) {
        const LEN_BASE: [u16; 29] = [
            3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99,
            115, 131, 163, 195, 227, 258,
        ];
        const LEN_EXTRA: [u8; 29] = [
            0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
        ];
        const DIST_BASE: [u16; 30] = [
            1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025,
            1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
        ];
        const DIST_EXTRA: [u8; 30] = [
            0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12,
            12, 13, 13,
        ];

        let mut lidx = 28usize;
        for i in 0..28 {
            if length < LEN_BASE[i + 1] as usize {
                lidx = i;
                break;
            }
        }
        self.write_fixed_lit(257 + lidx as u32);
        let le = LEN_EXTRA[lidx] as u32;
        if le > 0 {
            self.write_bits_lsb((length - LEN_BASE[lidx] as usize) as u32, le);
        }

        let mut didx = 29usize;
        for i in 0..29 {
            if distance < DIST_BASE[i + 1] as usize {
                didx = i;
                break;
            }
        }
        self.write_bits_lsb(FIXED_DIST_CODES[didx] as u32, 5);
        let de = DIST_EXTRA[didx] as u32;
        if de > 0 {
            self.write_bits_lsb((distance - DIST_BASE[didx] as usize) as u32, de);
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.bit_len > 0 {
            self.bytes.push((self.bit_buf & 0xFF) as u8);
        }
        self.bytes
    }
}

fn deflate_fixed_lz77(input: &[u8]) -> Vec<u8> {
    const HASH_BITS: usize = 15;
    const HASH_SIZE: usize = 1 << HASH_BITS;
    const WINDOW: usize = 32_768;

    let mut bw = BitWriter::new(input.len() / 2 + 16);
    // BFINAL = 1, BTYPE = 01 (Fixed Huffman).
    bw.write_bits_lsb(1, 1);
    bw.write_bits_lsb(1, 2);

    let mut head = vec![u32::MAX; HASH_SIZE];
    let mut prev = vec![u32::MAX; WINDOW];

    let hash3 = |pos: usize| -> usize {
        let a = input[pos] as usize;
        let b = input[pos + 1] as usize;
        let c = input[pos + 2] as usize;
        ((a << 10) ^ (b << 5) ^ c) & (HASH_SIZE - 1)
    };

    let n = input.len();
    let mut pos = 0usize;

    while pos < n {
        let mut best_len = 0usize;
        let mut best_dist = 0usize;

        if pos + 3 <= n {
            let h = hash3(pos);
            let mut candidate = head[h];
            prev[pos & (WINDOW - 1)] = candidate;
            head[h] = pos as u32;

            let max_len = (n - pos).min(258);
            let mut chain = 0usize;
            while candidate != u32::MAX && chain < 12 {
                let cpos = candidate as usize;
                let dist = pos - cpos;
                if dist == 0 || dist > WINDOW {
                    break;
                }
                if best_len < max_len
                    && input[cpos] == input[pos]
                    && input[cpos + best_len] == input[pos + best_len]
                {
                    let mut len = 0usize;
                    while len < max_len && input[cpos + len] == input[pos + len] {
                        len += 1;
                    }
                    if len > best_len && len >= 3 {
                        best_len = len;
                        best_dist = dist;
                        if best_len >= 64 || best_len == max_len {
                            break;
                        }
                    }
                }
                candidate = prev[cpos & (WINDOW - 1)];
                chain += 1;
            }
        }

        if best_len >= 3 {
            bw.write_match(best_len, best_dist);
            let end = pos + best_len;
            for p in (pos + 1)..end {
                if p + 3 <= n {
                    let h = hash3(p);
                    prev[p & (WINDOW - 1)] = head[h];
                    head[h] = p as u32;
                }
            }
            pos = end;
        } else {
            bw.write_fixed_lit(input[pos] as u32);
            pos += 1;
        }
    }

    bw.write_fixed_lit(256); // End of block.
    bw.finish()
}

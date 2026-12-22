//! Pure-Rust x86_64 COFF `.rsrc` resource object emitter (no `rc.exe` required).
//! Embeds a procedurally rendered Frutiger Aero glossy orb `.ico` (32/48/64),
//! `VS_VERSIONINFO` (`1.1.0.0`, `Sarjekar`), and a Per-Monitor V2 DPI XML manifest.

use std::env;
use std::fs;
use std::path::PathBuf;

type RsrcTypeGroup = (u32, Vec<(u32, Vec<u8>)>);

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let target = env::var("TARGET").unwrap_or_default();
    if !target.contains("windows") || !target.contains("x86_64") {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR missing"));
    let obj_path = out_dir.join("duotone_res.o");

    let icon32 = render_aero_icon_dib(32);
    let icon48 = render_aero_icon_dib(48);
    let icon64 = render_aero_icon_dib(64);
    let group_icon = build_group_icon(&[
        (32, 1, icon32.len()),
        (48, 2, icon48.len()),
        (64, 3, icon64.len()),
    ]);
    let version = build_version_info(
        "Duotone Studio CLI",
        "duotone-cli.exe",
        "Duotone Studio Command-Line Interface",
    );
    let manifest = build_manifest("Sarjekar.DuotoneStudio.CLI");

    let entries: Vec<RsrcTypeGroup> = vec![
        (3, vec![(1, icon32), (2, icon48), (3, icon64)]), // RT_ICON
        (14, vec![(1, group_icon)]),                      // RT_GROUP_ICON
        (16, vec![(1, version)]),                         // RT_VERSION
        (24, vec![(1, manifest)]),                        // RT_MANIFEST
    ];

    let coff = build_rsrc_coff(&entries);
    fs::write(&obj_path, coff).expect("failed writing duotone_res.o");
    println!("cargo:rustc-link-arg={}", obj_path.display());
}

fn render_aero_icon_dib(size: u32) -> Vec<u8> {
    let s = size as usize;
    let cx = (s as f32 - 1.0) * 0.5;
    let cy = (s as f32 - 1.0) * 0.5;
    let radius = s as f32 * 0.45;

    let mut xor_bgra = vec![0u8; s * s * 4];
    for y in 0..s {
        // DIB inside RT_ICON is bottom-up.
        let img_y = (s - 1 - y) as f32;
        for x in 0..s {
            let fx = x as f32;
            let dx = fx - cx;
            let dy = img_y - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            let edge = (radius + 0.7 - dist).clamp(0.0, 1.0);
            if edge <= 0.0 {
                continue;
            }
            let nx = dx / radius;
            let ny = dy / radius;
            let nz = (1.0 - (nx * nx + ny * ny).min(1.0)).sqrt();

            // Rich cobalt-to-aqua-to-emerald Frutiger Aero orb gradient.
            let t = (ny * 0.5 + 0.5).clamp(0.0, 1.0);
            let mut r = 8.0 * (1.0 - t) + 18.0 * t;
            let mut g = 75.0 * (1.0 - t) + 195.0 * t;
            let mut b = 225.0 * (1.0 - t) + 235.0 * t;

            // Emerald caustic glow at lower rim.
            let caustic =
                ((ny - 0.35).max(0.0) * 1.4).powf(2.0) * (1.0 - (nx.abs() * 0.7).min(1.0));
            g += caustic * 75.0;
            b += caustic * 15.0;

            // Half-tone diagonal sheen representing Duotone 1-bit identity.
            if (nx + ny) > 0.15 {
                let dither = (((x ^ y) & 1) as f32) * 0.5;
                if dither > 0.1 && dist < radius * 0.78 {
                    r += 24.0;
                    g += 38.0;
                    b += 26.0;
                }
            }

            // Crisp glossy top glass reflection arc.
            let refl_y = (ny + 0.42) / 0.44;
            let refl_x = nx / 0.68;
            let refl_d = (refl_x * refl_x + refl_y * refl_y).sqrt();
            let gloss = ((1.0 - refl_d).clamp(0.0, 1.0)).powf(1.4) * 0.78;
            r = r * (1.0 - gloss) + 255.0 * gloss;
            g = g * (1.0 - gloss) + 255.0 * gloss;
            b = b * (1.0 - gloss) + 255.0 * gloss;

            // Specular highlight dot.
            let spec =
                (1.0 - ((nx + 0.32).powi(2) + (ny + 0.42).powi(2)).sqrt() * 3.0).clamp(0.0, 1.0);
            r = (r + spec * 180.0).min(255.0);
            g = (g + spec * 180.0).min(255.0);
            b = (b + spec * 180.0).min(255.0);

            // Subtle icy rim Fresnel.
            let rim = (1.0 - nz).powf(3.0) * 0.45;
            r = (r + rim * 120.0).min(255.0);
            g = (g + rim * 210.0).min(255.0);
            b = (b + rim * 255.0).min(255.0);

            let p = (y * s + x) * 4;
            xor_bgra[p] = b.round().clamp(0.0, 255.0) as u8;
            xor_bgra[p + 1] = g.round().clamp(0.0, 255.0) as u8;
            xor_bgra[p + 2] = r.round().clamp(0.0, 255.0) as u8;
            xor_bgra[p + 3] = (edge * 255.0).round() as u8;
        }
    }

    let and_stride = (s.div_ceil(8)).div_ceil(4) * 4;
    let mut and_mask = vec![0u8; and_stride * s];
    for y in 0..s {
        for x in 0..s {
            let a = xor_bgra[(y * s + x) * 4 + 3];
            if a < 16 {
                and_mask[y * and_stride + x / 8] |= 1 << (7 - (x & 7));
            }
        }
    }

    // BITMAPINFOHEADER (40 bytes) with doubled height (XOR + AND).
    let mut dib = Vec::with_capacity(40 + xor_bgra.len() + and_mask.len());
    dib.extend_from_slice(&40u32.to_le_bytes());
    dib.extend_from_slice(&(size as i32).to_le_bytes());
    dib.extend_from_slice(&((size * 2) as i32).to_le_bytes());
    dib.extend_from_slice(&1u16.to_le_bytes()); // planes
    dib.extend_from_slice(&32u16.to_le_bytes()); // bpp
    dib.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    dib.extend_from_slice(&((xor_bgra.len() + and_mask.len()) as u32).to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&xor_bgra);
    dib.extend_from_slice(&and_mask);
    dib
}

fn build_group_icon(icons: &[(u8, u16, usize)]) -> Vec<u8> {
    let mut out = Vec::with_capacity(6 + icons.len() * 14);
    out.extend_from_slice(&0u16.to_le_bytes()); // reserved
    out.extend_from_slice(&1u16.to_le_bytes()); // type = ICO
    out.extend_from_slice(&(icons.len() as u16).to_le_bytes());
    for &(dim, id, byte_len) in icons {
        out.push(dim); // width
        out.push(dim); // height
        out.push(0); // colors
        out.push(0); // reserved
        out.extend_from_slice(&1u16.to_le_bytes()); // planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bit count
        out.extend_from_slice(&(byte_len as u32).to_le_bytes());
        out.extend_from_slice(&id.to_le_bytes());
    }
    out
}

fn align4(buf: &mut Vec<u8>) {
    while !buf.len().is_multiple_of(4) {
        buf.push(0);
    }
}

fn push_utf16_z(buf: &mut Vec<u8>, s: &str) {
    for u in s.encode_utf16() {
        buf.extend_from_slice(&u.to_le_bytes());
    }
    buf.extend_from_slice(&0u16.to_le_bytes());
}

fn version_string_entry(key: &str, val: &str) -> Vec<u8> {
    let mut body = Vec::new();
    let val_words = val.encode_utf16().count() + 1;
    body.extend_from_slice(&0u16.to_le_bytes()); // length placeholder
    body.extend_from_slice(&(val_words as u16).to_le_bytes());
    body.extend_from_slice(&1u16.to_le_bytes()); // text type
    push_utf16_z(&mut body, key);
    align4(&mut body);
    push_utf16_z(&mut body, val);
    let len = body.len() as u16;
    body[0..2].copy_from_slice(&len.to_le_bytes());
    body
}

fn build_version_info(product: &str, orig_name: &str, file_desc: &str) -> Vec<u8> {
    let mut st = Vec::new();
    let st_items = [
        ("CompanyName", "Sarjekar"),
        ("FileDescription", file_desc),
        ("FileVersion", "1.1.0.0"),
        ("InternalName", orig_name),
        ("LegalCopyright", "Copyright (c) 2026 Sarjekar"),
        ("OriginalFilename", orig_name),
        ("ProductName", product),
        ("ProductVersion", "1.1.0.0"),
    ];
    st.extend_from_slice(&0u16.to_le_bytes()); // length placeholder
    st.extend_from_slice(&0u16.to_le_bytes()); // value length
    st.extend_from_slice(&1u16.to_le_bytes()); // text
    push_utf16_z(&mut st, "040904B0");
    align4(&mut st);
    for (k, v) in st_items {
        let ent = version_string_entry(k, v);
        st.extend_from_slice(&ent);
        align4(&mut st);
    }
    let st_len = st.len() as u16;
    st[0..2].copy_from_slice(&st_len.to_le_bytes());

    let mut sfi = Vec::new();
    sfi.extend_from_slice(&0u16.to_le_bytes());
    sfi.extend_from_slice(&0u16.to_le_bytes());
    sfi.extend_from_slice(&1u16.to_le_bytes());
    push_utf16_z(&mut sfi, "StringFileInfo");
    align4(&mut sfi);
    sfi.extend_from_slice(&st);
    let sfi_len = sfi.len() as u16;
    sfi[0..2].copy_from_slice(&sfi_len.to_le_bytes());

    // VarFileInfo Translation (0x0409, 0x04B0)
    let mut var = Vec::new();
    var.extend_from_slice(&0u16.to_le_bytes());
    var.extend_from_slice(&4u16.to_le_bytes());
    var.extend_from_slice(&0u16.to_le_bytes());
    push_utf16_z(&mut var, "Translation");
    align4(&mut var);
    var.extend_from_slice(&0x0409u16.to_le_bytes());
    var.extend_from_slice(&0x04B0u16.to_le_bytes());
    let var_len = var.len() as u16;
    var[0..2].copy_from_slice(&var_len.to_le_bytes());

    let mut vfi = Vec::new();
    vfi.extend_from_slice(&0u16.to_le_bytes());
    vfi.extend_from_slice(&0u16.to_le_bytes());
    vfi.extend_from_slice(&1u16.to_le_bytes());
    push_utf16_z(&mut vfi, "VarFileInfo");
    align4(&mut vfi);
    vfi.extend_from_slice(&var);
    let vfi_len = vfi.len() as u16;
    vfi[0..2].copy_from_slice(&vfi_len.to_le_bytes());

    // VS_FIXEDFILEINFO (52 bytes)
    let mut ffi = [0u8; 52];
    ffi[0..4].copy_from_slice(&0xFEEF_04BDu32.to_le_bytes());
    ffi[4..8].copy_from_slice(&0x0001_0000u32.to_le_bytes());
    ffi[8..12].copy_from_slice(&0x0001_0001u32.to_le_bytes()); // FileVersionMS = 1.1
    ffi[12..16].copy_from_slice(&0x0000_0000u32.to_le_bytes()); // FileVersionLS = 0.0
    ffi[16..20].copy_from_slice(&0x0001_0001u32.to_le_bytes()); // ProductVersionMS
    ffi[20..24].copy_from_slice(&0x0000_0000u32.to_le_bytes()); // ProductVersionLS
    ffi[24..28].copy_from_slice(&0x3Fu32.to_le_bytes()); // dwFileFlagsMask
    ffi[32..36].copy_from_slice(&0x0004_0004u32.to_le_bytes()); // VOS_NT_WINDOWS32
    ffi[36..40].copy_from_slice(&0x0000_0001u32.to_le_bytes()); // VFT_APP

    let mut root = Vec::new();
    root.extend_from_slice(&0u16.to_le_bytes());
    root.extend_from_slice(&52u16.to_le_bytes());
    root.extend_from_slice(&0u16.to_le_bytes()); // binary value
    push_utf16_z(&mut root, "VS_VERSION_INFO");
    align4(&mut root);
    root.extend_from_slice(&ffi);
    align4(&mut root);
    root.extend_from_slice(&sfi);
    align4(&mut root);
    root.extend_from_slice(&vfi);
    let root_len = root.len() as u16;
    root[0..2].copy_from_slice(&root_len.to_le_bytes());
    root
}

fn build_manifest(identity: &str) -> Vec<u8> {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="1.1.0.0" processorArchitecture="amd64" name="{identity}" type="win32"/>
  <description>Duotone Studio - 1-Bit and Multi-Tone Dither Studio</description>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}}"/>
      <supportedOS Id="{{1f676c76-80e1-4239-95bb-83d0f6d0da78}}"/>
      <supportedOS Id="{{4a2f28e3-53b9-4441-ba9c-d69d4a4a6e38}}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    </windowsSettings>
  </application>
</assembly>
"#
    )
    .into_bytes()
}

fn build_rsrc_coff(entries: &[RsrcTypeGroup]) -> Vec<u8> {
    let mut rsrc = Vec::new();
    let num_types = entries.len();
    let root_size = 16 + num_types * 8;
    rsrc.resize(root_size, 0);

    // Level 1 header.
    rsrc[14..16].copy_from_slice(&(num_types as u16).to_le_bytes());

    let mut data_entries: Vec<(usize, usize)> = Vec::new(); // (data_entry_offset, payload_index)
    let mut payloads: Vec<&[u8]> = Vec::new();

    for (ti, (type_id, items)) in entries.iter().enumerate() {
        let l2_off = rsrc.len();
        let l2_size = 16 + items.len() * 8;
        rsrc.resize(l2_off + l2_size, 0);

        let root_ent = 16 + ti * 8;
        rsrc[root_ent..root_ent + 4].copy_from_slice(&type_id.to_le_bytes());
        rsrc[root_ent + 4..root_ent + 8]
            .copy_from_slice(&(0x8000_0000 | l2_off as u32).to_le_bytes());

        rsrc[l2_off + 14..l2_off + 16].copy_from_slice(&(items.len() as u16).to_le_bytes());

        for (ii, (res_id, payload)) in items.iter().enumerate() {
            let l3_off = rsrc.len();
            rsrc.resize(l3_off + 24, 0); // 16-byte dir + 1 entry

            let l2_ent = l2_off + 16 + ii * 8;
            rsrc[l2_ent..l2_ent + 4].copy_from_slice(&res_id.to_le_bytes());
            rsrc[l2_ent + 4..l2_ent + 8]
                .copy_from_slice(&(0x8000_0000 | l3_off as u32).to_le_bytes());

            rsrc[l3_off + 14..l3_off + 16].copy_from_slice(&1u16.to_le_bytes());
            let de_off = rsrc.len();
            rsrc.resize(de_off + 16, 0);

            // Language 0x0409 (en-US).
            rsrc[l3_off + 16..l3_off + 20].copy_from_slice(&0x0409u32.to_le_bytes());
            rsrc[l3_off + 20..l3_off + 24].copy_from_slice(&(de_off as u32).to_le_bytes());

            data_entries.push((de_off, payloads.len()));
            payloads.push(payload.as_slice());
        }
    }

    // Align payload block to 8 bytes.
    while rsrc.len() % 8 != 0 {
        rsrc.push(0);
    }

    // Emit payloads and patch IMAGE_RESOURCE_DATA_ENTRY + collect ADDR32NB relocations.
    let mut relocs: Vec<u32> = Vec::with_capacity(data_entries.len());
    for (de_off, pidx) in data_entries {
        while rsrc.len() % 8 != 0 {
            rsrc.push(0);
        }
        let payload = payloads[pidx];
        let payload_off = rsrc.len() as u32;
        rsrc.extend_from_slice(payload);

        rsrc[de_off..de_off + 4].copy_from_slice(&payload_off.to_le_bytes());
        rsrc[de_off + 4..de_off + 8].copy_from_slice(&(payload.len() as u32).to_le_bytes());
        relocs.push(de_off as u32);
    }

    while rsrc.len() % 4 != 0 {
        rsrc.push(0);
    }

    let raw_ptr = 60u32; // 20-byte COFF header + 40-byte section header
    let reloc_ptr = raw_ptr + rsrc.len() as u32;
    let sym_ptr = reloc_ptr + (relocs.len() as u32) * 10;

    let mut obj = Vec::with_capacity(sym_ptr as usize + 22);
    // COFF File Header (20 bytes).
    obj.extend_from_slice(&0x8664u16.to_le_bytes()); // IMAGE_FILE_MACHINE_AMD64
    obj.extend_from_slice(&1u16.to_le_bytes()); // NumberOfSections
    obj.extend_from_slice(&0u32.to_le_bytes()); // TimeDateStamp
    obj.extend_from_slice(&sym_ptr.to_le_bytes()); // PointerToSymbolTable
    obj.extend_from_slice(&1u32.to_le_bytes()); // NumberOfSymbols
    obj.extend_from_slice(&0u16.to_le_bytes()); // SizeOfOptionalHeader
    obj.extend_from_slice(&0u16.to_le_bytes()); // Characteristics

    // Section Header `.rsrc` (40 bytes).
    obj.extend_from_slice(b".rsrc\0\0\0");
    obj.extend_from_slice(&0u32.to_le_bytes()); // VirtualSize
    obj.extend_from_slice(&0u32.to_le_bytes()); // VirtualAddress
    obj.extend_from_slice(&(rsrc.len() as u32).to_le_bytes());
    obj.extend_from_slice(&raw_ptr.to_le_bytes());
    obj.extend_from_slice(&reloc_ptr.to_le_bytes());
    obj.extend_from_slice(&0u32.to_le_bytes()); // PointerToLinenumbers
    obj.extend_from_slice(&(relocs.len() as u16).to_le_bytes());
    obj.extend_from_slice(&0u16.to_le_bytes()); // NumberOfLinenumbers
    obj.extend_from_slice(&0x4000_0040u32.to_le_bytes()); // INITIALIZED_DATA | MEM_READ

    // Section bytes.
    obj.extend_from_slice(&rsrc);

    // Relocations (IMAGE_REL_AMD64_ADDR32NB = 3).
    for r_off in relocs {
        obj.extend_from_slice(&r_off.to_le_bytes());
        obj.extend_from_slice(&0u32.to_le_bytes()); // SymbolTableIndex = 0
        obj.extend_from_slice(&3u16.to_le_bytes()); // ADDR32NB
    }

    // Symbol Table (1 static symbol for `.rsrc` section).
    obj.extend_from_slice(b".rsrc\0\0\0");
    obj.extend_from_slice(&0u32.to_le_bytes()); // Value
    obj.extend_from_slice(&1i16.to_le_bytes()); // SectionNumber (1-based)
    obj.extend_from_slice(&0u16.to_le_bytes()); // Type
    obj.push(3u8); // IMAGE_SYM_CLASS_STATIC
    obj.push(0u8); // NumberOfAuxSymbols

    // Empty string table (size = 4).
    obj.extend_from_slice(&4u32.to_le_bytes());

    obj
}

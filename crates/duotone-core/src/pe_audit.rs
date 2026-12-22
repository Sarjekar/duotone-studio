//! Pure-Rust PE64 binary auditor (no `dumpbin.exe` required).
//! Verifies Subsystem, `.rsrc` icon/version/manifest entries, and Import Table DLL whitelist.

use std::fs;
use std::path::Path;

/// Parsed PE64 audit report.
#[derive(Clone, Debug)]
pub struct Pe64Report {
    pub machine: u16,
    pub subsystem: u16,
    pub imports: Vec<String>,
    pub has_rsrc_section: bool,
    pub rsrc_types: Vec<u32>,
    pub version_contains_author: bool,
    pub version_contains_version: bool,
    pub manifest_has_per_monitor_v2: bool,
}

#[derive(Clone, Copy)]
struct SectionHeader {
    virtual_address: u32,
    virtual_size: u32,
    raw_ptr: u32,
    raw_size: u32,
    name: [u8; 8],
}

impl SectionHeader {
    fn rva_to_offset(&self, rva: u32) -> Option<usize> {
        let span = self.virtual_size.max(self.raw_size);
        if rva >= self.virtual_address && rva < self.virtual_address.saturating_add(span) {
            let delta = rva - self.virtual_address;
            if delta < self.raw_size {
                return Some((self.raw_ptr + delta) as usize);
            }
        }
        None
    }
}

fn read_u16(b: &[u8], off: usize) -> Result<u16, String> {
    if off + 2 > b.len() {
        return Err("Unexpected EOF reading u16".into());
    }
    Ok(u16::from_le_bytes([b[off], b[off + 1]]))
}

fn read_u32(b: &[u8], off: usize) -> Result<u32, String> {
    if off + 4 > b.len() {
        return Err("Unexpected EOF reading u32".into());
    }
    Ok(u32::from_le_bytes([
        b[off],
        b[off + 1],
        b[off + 2],
        b[off + 3],
    ]))
}

fn read_cstr(b: &[u8], off: usize) -> Option<String> {
    if off >= b.len() {
        return None;
    }
    let end = b[off..].iter().position(|&c| c == 0)?;
    Some(String::from_utf8_lossy(&b[off..off + end]).into_owned())
}

fn rva_to_off(sections: &[SectionHeader], rva: u32) -> Option<usize> {
    for s in sections {
        if let Some(off) = s.rva_to_offset(rva) {
            return Some(off);
        }
    }
    None
}

pub fn audit_pe64_file(path: &Path) -> Result<Pe64Report, String> {
    let data = fs::read(path).map_err(|e| format!("Failed reading '{}': {e}", path.display()))?;
    audit_pe64_bytes(&data)
}

pub fn audit_pe64_bytes(data: &[u8]) -> Result<Pe64Report, String> {
    if data.len() < 64 || &data[0..2] != b"MZ" {
        return Err("Missing MZ DOS header".into());
    }
    let pe_off = read_u32(data, 0x3C)? as usize;
    if pe_off + 24 > data.len() || &data[pe_off..pe_off + 4] != b"PE\0\0" {
        return Err("Missing PE signature".into());
    }

    let coff = pe_off + 4;
    let machine = read_u16(data, coff)?;
    let num_sections = read_u16(data, coff + 2)? as usize;
    let opt_size = read_u16(data, coff + 16)? as usize;

    let opt = coff + 20;
    let magic = read_u16(data, opt)?;
    if magic != 0x020B {
        return Err(format!("Expected PE32+ (0x020B), got 0x{magic:04X}"));
    }
    let subsystem = read_u16(data, opt + 68)?;
    let num_dirs = read_u32(data, opt + 108)? as usize;

    let dd_base = opt + 112;
    let import_rva = if num_dirs > 1 {
        read_u32(data, dd_base + 8)?
    } else {
        0
    };
    let rsrc_rva = if num_dirs > 2 {
        read_u32(data, dd_base + 16)?
    } else {
        0
    };
    let rsrc_size = if num_dirs > 2 {
        read_u32(data, dd_base + 20)?
    } else {
        0
    };

    let sec_base = opt + opt_size;
    let mut sections = Vec::with_capacity(num_sections);
    let mut has_rsrc_section = false;
    for i in 0..num_sections {
        let so = sec_base + i * 40;
        let mut name = [0u8; 8];
        if so + 40 > data.len() {
            return Err("Truncated section header".into());
        }
        name.copy_from_slice(&data[so..so + 8]);
        if name.starts_with(b".rsrc") {
            has_rsrc_section = true;
        }
        sections.push(SectionHeader {
            name,
            virtual_size: read_u32(data, so + 8)?,
            virtual_address: read_u32(data, so + 12)?,
            raw_size: read_u32(data, so + 16)?,
            raw_ptr: read_u32(data, so + 20)?,
        });
    }

    // Parse Import Table DLL names.
    let mut imports = Vec::new();
    if import_rva != 0
        && let Some(mut imp_off) = rva_to_off(&sections, import_rva)
    {
        while imp_off + 20 <= data.len() {
            let name_rva = read_u32(data, imp_off + 12)?;
            let first_thunk = read_u32(data, imp_off + 16)?;
            if name_rva == 0 && first_thunk == 0 {
                break;
            }
            if let Some(noff) = rva_to_off(&sections, name_rva)
                && let Some(dll) = read_cstr(data, noff)
            {
                imports.push(dll);
            }
            imp_off += 20;
        }
    }

    // Parse .rsrc top-level types and inspect RT_VERSION & RT_MANIFEST payloads.
    let mut rsrc_types = Vec::new();
    let mut version_contains_author = false;
    let mut version_contains_version = false;
    let mut manifest_has_per_monitor_v2 = false;

    if rsrc_rva != 0
        && rsrc_size > 0
        && let Some(rsrc_base) = rva_to_off(&sections, rsrc_rva)
    {
        let named = read_u16(data, rsrc_base + 12).unwrap_or(0) as usize;
        let id_count = read_u16(data, rsrc_base + 14).unwrap_or(0) as usize;
        let total = named + id_count;

        for i in 0..total {
            let ent = rsrc_base + 16 + i * 8;
            if ent + 8 > data.len() {
                break;
            }
            let type_id = read_u32(data, ent).unwrap_or(0);
            let sub_off = read_u32(data, ent + 4).unwrap_or(0);
            if (type_id & 0x8000_0000) == 0 {
                rsrc_types.push(type_id);
            }
            // Collect raw data entries up to 3 levels deep for version & manifest checks.
            if (sub_off & 0x8000_0000) != 0 {
                let mut payloads = Vec::new();
                collect_rsrc_payloads(
                    data,
                    &sections,
                    rsrc_base,
                    rsrc_base + (sub_off & 0x7FFF_FFFF) as usize,
                    &mut payloads,
                );
                if type_id == 16 {
                    // RT_VERSION (UTF-16LE)
                    let author_u16: Vec<u8> = "Sarjekar"
                        .encode_utf16()
                        .flat_map(u16::to_le_bytes)
                        .collect();
                    let ver_u16: Vec<u8> = env!("CARGO_PKG_VERSION")
                        .encode_utf16()
                        .flat_map(u16::to_le_bytes)
                        .collect();
                    for p in payloads {
                        if contains_subslice(p, &author_u16) {
                            version_contains_author = true;
                        }
                        if contains_subslice(p, &ver_u16) {
                            version_contains_version = true;
                        }
                    }
                } else if type_id == 24 {
                    // RT_MANIFEST (UTF-8 XML)
                    for p in payloads {
                        let s = String::from_utf8_lossy(p);
                        if s.contains("PerMonitorV2") {
                            manifest_has_per_monitor_v2 = true;
                        }
                    }
                }
            }
        }
    }

    // Keep field referenced cleanly.
    let _ = sections.first().map(|s| s.name);

    Ok(Pe64Report {
        machine,
        subsystem,
        imports,
        has_rsrc_section,
        rsrc_types,
        version_contains_author,
        version_contains_version,
        manifest_has_per_monitor_v2,
    })
}

fn collect_rsrc_payloads<'a>(
    data: &'a [u8],
    sections: &[SectionHeader],
    rsrc_base: usize,
    dir_off: usize,
    out: &mut Vec<&'a [u8]>,
) {
    if dir_off + 16 > data.len() {
        return;
    }
    let named = read_u16(data, dir_off + 12).unwrap_or(0) as usize;
    let id_count = read_u16(data, dir_off + 14).unwrap_or(0) as usize;
    for i in 0..(named + id_count) {
        let ent = dir_off + 16 + i * 8;
        if ent + 8 > data.len() {
            break;
        }
        let target = read_u32(data, ent + 4).unwrap_or(0);
        if (target & 0x8000_0000) != 0 {
            let next = rsrc_base + (target & 0x7FFF_FFFF) as usize;
            if next != dir_off {
                collect_rsrc_payloads(data, sections, rsrc_base, next, out);
            }
        } else {
            let de = rsrc_base + target as usize;
            if de + 8 <= data.len() {
                let data_rva = read_u32(data, de).unwrap_or(0);
                let data_sz = read_u32(data, de + 4).unwrap_or(0) as usize;
                if let Some(off) = rva_to_off(sections, data_rva)
                    && off + data_sz <= data.len()
                {
                    out.push(&data[off..off + data_sz]);
                }
            }
        }
    }
}

fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// Returns true if the DLL name is an allowed built-in Windows 10/11 system DLL.
pub fn is_allowed_windows_system_dll(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower.starts_with("api-ms-win-") || lower.starts_with("ext-ms-win-") {
        return true;
    }
    matches!(
        lower.as_str(),
        "kernel32.dll"
            | "kernelbase.dll"
            | "user32.dll"
            | "gdi32.dll"
            | "gdi32full.dll"
            | "dwmapi.dll"
            | "ole32.dll"
            | "oleaut32.dll"
            | "shell32.dll"
            | "shlwapi.dll"
            | "comdlg32.dll"
            | "comctl32.dll"
            | "advapi32.dll"
            | "windowscodecs.dll"
            | "ucrtbase.dll"
            | "msvcrt.dll"
            | "ntdll.dll"
            | "ws2_32.dll"
            | "userenv.dll"
            | "dbghelp.dll"
            | "psapi.dll"
            | "bcrypt.dll"
            | "bcryptprimitives.dll"
            | "synchronization.dll"
            | "imm32.dll"
            | "uxtheme.dll"
            | "shcore.dll"
            | "win32u.dll"
    )
}

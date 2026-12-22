//! Isolated audited `unsafe` Windows Imaging Component (WIC) COM image decoder.
//! Decodes PNG, JPEG, BMP, TIFF, WebP, and GIF (first frame) with EXIF orientation
//! correction and RGBA8 normalization using built-in `ole32.dll` and `windowscodecs.dll`.

use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr;

#[repr(C)]
#[derive(Clone, Copy)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

const CLSID_WIC_IMAGING_FACTORY: Guid = Guid {
    data1: 0xCACA_F262,
    data2: 0x9370,
    data3: 0x4615,
    data4: [0xA1, 0x3B, 0x9F, 0x55, 0x39, 0xDA, 0x4C, 0x0A],
};

const IID_WIC_IMAGING_FACTORY: Guid = Guid {
    data1: 0xEC5E_C8A9,
    data2: 0xC395,
    data3: 0x4314,
    data4: [0x9C, 0x77, 0x54, 0xD7, 0xA9, 0x35, 0xFF, 0x70],
};

const GUID_WIC_PIXEL_FORMAT_32BPP_RGBA: Guid = Guid {
    data1: 0xF5C7_AD2D,
    data2: 0x6A8D,
    data3: 0x43DD,
    data4: [0xA7, 0xA8, 0xA2, 0x99, 0x35, 0x26, 0x1A, 0xE9],
};

const CLSCTX_INPROC_SERVER: u32 = 1;
const GENERIC_READ: u32 = 0x8000_0000;
const WIC_DECODE_METADATA_CACHE_ON_LOAD: u32 = 1;
const WIC_BITMAP_DITHER_TYPE_NONE: u32 = 0;
const WIC_BITMAP_PALETTE_TYPE_CUSTOM: u32 = 0;
const COINIT_APARTMENTTHREADED: u32 = 0x2;
const RPC_E_CHANGED_MODE: i32 = -2_147_417_850; // 0x80010106

// WICBitmapTransformOptions
const WIC_TRANSFORM_ROTATE0: u32 = 0x00;
const WIC_TRANSFORM_ROTATE90: u32 = 0x01;
const WIC_TRANSFORM_ROTATE180: u32 = 0x02;
const WIC_TRANSFORM_ROTATE270: u32 = 0x03;
const WIC_TRANSFORM_FLIP_HORIZONTAL: u32 = 0x08;
const WIC_TRANSFORM_FLIP_VERTICAL: u32 = 0x10;

#[repr(C)]
struct PropVariant {
    vt: u16,
    reserved1: u16,
    reserved2: u16,
    reserved3: u16,
    data: [u8; 16],
}

#[link(name = "ole32", kind = "raw-dylib")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: *mut c_void, co_init: u32) -> i32;
    fn CoUninitialize();
    fn CoCreateInstance(
        rclsid: *const Guid,
        p_unk_outer: *mut c_void,
        dw_cls_context: u32,
        riid: *const Guid,
        ppv: *mut *mut c_void,
    ) -> i32;
    fn PropVariantClear(pvar: *mut PropVariant) -> i32;
}

#[repr(C)]
struct IUnknownVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

#[repr(C)]
struct ComPtr(*mut c_void);

impl ComPtr {
    fn null() -> Self {
        Self(ptr::null_mut())
    }

    fn as_ptr(&self) -> *mut c_void {
        self.0
    }

    fn is_null(&self) -> bool {
        self.0.is_null()
    }

    unsafe fn vtbl_fn(&self, index: usize) -> usize {
        unsafe {
            let vtbl = *(self.0 as *const *const usize);
            *vtbl.add(index)
        }
    }
}

impl Drop for ComPtr {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let vtbl = *(self.0 as *const *const IUnknownVtbl);
                ((*vtbl).release)(self.0);
            }
            self.0 = ptr::null_mut();
        }
    }
}

struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    fn init() -> Self {
        let hr = unsafe { CoInitializeEx(ptr::null_mut(), COINIT_APARTMENTTHREADED) };
        // S_OK (0) or S_FALSE (1) require balanced CoUninitialize.
        Self {
            should_uninit: hr >= 0 && hr != RPC_E_CHANGED_MODE,
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

fn to_wide_null(s: &std::ffi::OsStr) -> Vec<u16> {
    let mut v: Vec<u16> = s.encode_wide().collect();
    v.push(0);
    v
}

/// Decodes an image file via Windows WIC into RGBA8 pixels with EXIF orientation applied.
pub fn decode_image_wic(path: &Path) -> Result<(u32, u32, Vec<u8>), String> {
    let _com = ComGuard::init();

    let mut factory = ComPtr::null();
    let hr = unsafe {
        CoCreateInstance(
            &CLSID_WIC_IMAGING_FACTORY,
            ptr::null_mut(),
            CLSCTX_INPROC_SERVER,
            &IID_WIC_IMAGING_FACTORY,
            &mut factory.0,
        )
    };
    if hr < 0 || factory.is_null() {
        return Err(format!(
            "Failed to initialize Windows WIC (HRESULT 0x{hr:08X})"
        ));
    }

    let wide_path = to_wide_null(path.as_os_str());
    let mut decoder = ComPtr::null();
    let hr = unsafe {
        type FnCreateDecoder = unsafe extern "system" fn(
            *mut c_void,
            *const u16,
            *const Guid,
            u32,
            u32,
            *mut *mut c_void,
        ) -> i32;
        let f: FnCreateDecoder = std::mem::transmute(factory.vtbl_fn(3));
        f(
            factory.as_ptr(),
            wide_path.as_ptr(),
            ptr::null(),
            GENERIC_READ,
            WIC_DECODE_METADATA_CACHE_ON_LOAD,
            &mut decoder.0,
        )
    };
    if hr < 0 || decoder.is_null() {
        return Err(format!(
            "Windows WIC could not decode '{}' (HRESULT 0x{hr:08X})",
            path.display()
        ));
    }

    let mut frame = ComPtr::null();
    let hr = unsafe {
        type FnGetFrame = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32;
        let f: FnGetFrame = std::mem::transmute(decoder.vtbl_fn(13));
        f(decoder.as_ptr(), 0, &mut frame.0)
    };
    if hr < 0 || frame.is_null() {
        return Err(format!("Failed reading image frame (HRESULT 0x{hr:08X})"));
    }

    // Read EXIF orientation if present.
    let orientation = read_exif_orientation(&frame).unwrap_or(1);

    // Convert pixel format to 32bpp RGBA.
    let mut converter = ComPtr::null();
    let hr = unsafe {
        type FnCreateConverter = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32;
        let f: FnCreateConverter = std::mem::transmute(factory.vtbl_fn(10));
        f(factory.as_ptr(), &mut converter.0)
    };
    if hr < 0 || converter.is_null() {
        return Err("Failed creating WIC format converter".into());
    }

    let hr = unsafe {
        type FnInitConv = unsafe extern "system" fn(
            *mut c_void,
            *mut c_void,
            *const Guid,
            u32,
            *mut c_void,
            f64,
            u32,
        ) -> i32;
        let f: FnInitConv = std::mem::transmute(converter.vtbl_fn(8));
        f(
            converter.as_ptr(),
            frame.as_ptr(),
            &GUID_WIC_PIXEL_FORMAT_32BPP_RGBA,
            WIC_BITMAP_DITHER_TYPE_NONE,
            ptr::null_mut(),
            0.0,
            WIC_BITMAP_PALETTE_TYPE_CUSTOM,
        )
    };
    if hr < 0 {
        return Err(format!("WIC RGBA conversion failed (HRESULT 0x{hr:08X})"));
    }

    // Apply EXIF flip/rotation if orientation != 1.
    let transform_opts = match orientation {
        2 => WIC_TRANSFORM_FLIP_HORIZONTAL,
        3 => WIC_TRANSFORM_ROTATE180,
        4 => WIC_TRANSFORM_FLIP_VERTICAL,
        5 => WIC_TRANSFORM_ROTATE90 | WIC_TRANSFORM_FLIP_HORIZONTAL,
        6 => WIC_TRANSFORM_ROTATE90,
        7 => WIC_TRANSFORM_ROTATE270 | WIC_TRANSFORM_FLIP_HORIZONTAL,
        8 => WIC_TRANSFORM_ROTATE270,
        _ => WIC_TRANSFORM_ROTATE0,
    };

    let mut rotator = ComPtr::null();
    let source = if transform_opts != WIC_TRANSFORM_ROTATE0 {
        let hr = unsafe {
            type FnCreateRot = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32;
            let f: FnCreateRot = std::mem::transmute(factory.vtbl_fn(13));
            f(factory.as_ptr(), &mut rotator.0)
        };
        if hr >= 0 && !rotator.is_null() {
            let hr_init = unsafe {
                type FnInitRot = unsafe extern "system" fn(*mut c_void, *mut c_void, u32) -> i32;
                let f: FnInitRot = std::mem::transmute(rotator.vtbl_fn(8));
                f(rotator.as_ptr(), converter.as_ptr(), transform_opts)
            };
            if hr_init >= 0 { &rotator } else { &converter }
        } else {
            &converter
        }
    } else {
        &converter
    };

    let mut w = 0u32;
    let mut h = 0u32;
    let hr = unsafe {
        type FnGetSize = unsafe extern "system" fn(*mut c_void, *mut u32, *mut u32) -> i32;
        let f: FnGetSize = std::mem::transmute(source.vtbl_fn(3));
        f(source.as_ptr(), &mut w, &mut h)
    };
    if hr < 0 || w == 0 || h == 0 {
        return Err("Failed reading image dimensions from WIC".into());
    }

    let stride = w
        .checked_mul(4)
        .ok_or_else(|| "Image stride overflow".to_string())?;
    let total = (stride as usize)
        .checked_mul(h as usize)
        .ok_or_else(|| "Image buffer overflow".to_string())?;
    // BUG-CORE-09 fix: guard `total as u32` cast and cap absurdly huge image allocations.
    if total > u32::MAX as usize || total > 512 * 1024 * 1024 {
        return Err(format!(
            "Image dimensions {w}x{h} exceed 512 MB safety limit"
        ));
    }
    let mut rgba = vec![0u8; total];

    let hr = unsafe {
        type FnCopyPixels =
            unsafe extern "system" fn(*mut c_void, *const c_void, u32, u32, *mut u8) -> i32;
        let f: FnCopyPixels = std::mem::transmute(source.vtbl_fn(7));
        f(
            source.as_ptr(),
            ptr::null(),
            stride,
            total as u32,
            rgba.as_mut_ptr(),
        )
    };
    if hr < 0 {
        return Err(format!("WIC CopyPixels failed (HRESULT 0x{hr:08X})"));
    }

    Ok((w, h, rgba))
}

fn read_exif_orientation(frame: &ComPtr) -> Option<u16> {
    let mut reader = ComPtr::null();
    let hr = unsafe {
        type FnGetMeta = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32;
        let f: FnGetMeta = std::mem::transmute(frame.vtbl_fn(8));
        f(frame.as_ptr(), &mut reader.0)
    };
    if hr < 0 || reader.is_null() {
        return None;
    }

    let queries = ["/app1/ifd/{ushort=274}", "/ifd/{ushort=274}"];
    for q in queries {
        let mut wide: Vec<u16> = q.encode_utf16().collect();
        wide.push(0);
        let mut pv = PropVariant {
            vt: 0,
            reserved1: 0,
            reserved2: 0,
            reserved3: 0,
            data: [0; 16],
        };
        let hr = unsafe {
            type FnGetByName =
                unsafe extern "system" fn(*mut c_void, *const u16, *mut PropVariant) -> i32;
            let f: FnGetByName = std::mem::transmute(reader.vtbl_fn(5));
            f(reader.as_ptr(), wide.as_ptr(), &mut pv)
        };
        if hr >= 0 {
            let val = match pv.vt {
                18 => Some(u16::from_le_bytes([pv.data[0], pv.data[1]])), // VT_UI2
                2 => Some(i16::from_le_bytes([pv.data[0], pv.data[1]]).max(1) as u16), // VT_I2
                _ => None,
            };
            unsafe {
                PropVariantClear(&mut pv);
            }
            if val.is_some() {
                return val;
            }
        }
    }
    None
}

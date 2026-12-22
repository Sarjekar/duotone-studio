//! Hand-written zero-dependency Win32 FFI bindings, RAII handle wrappers, and
//! runtime `GetProcAddress` loaders for Windows 10/11 DPI & DWM APIs.

#![allow(non_snake_case, dead_code, clippy::upper_case_acronyms)]

use duotone_core::color::Rgb;
use std::ffi::{CString, OsString, c_void};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::ptr;

pub(crate) type HWND = *mut c_void;
pub(crate) type HINSTANCE = *mut c_void;
pub(crate) type HDC = *mut c_void;
pub(crate) type HBITMAP = *mut c_void;
pub(crate) type HFONT = *mut c_void;
pub(crate) type HICON = *mut c_void;
pub(crate) type HCURSOR = *mut c_void;
pub(crate) type HBRUSH = *mut c_void;
pub(crate) type HGDIOBJ = *mut c_void;
pub(crate) type HDROP = *mut c_void;
pub(crate) type WPARAM = usize;
pub(crate) type LPARAM = isize;
pub(crate) type LRESULT = isize;

pub(crate) const WM_DESTROY: u32 = 0x0002;
pub(crate) const WM_SIZE: u32 = 0x0005;
pub(crate) const WM_PAINT: u32 = 0x000F;
pub(crate) const WM_CLOSE: u32 = 0x0010;
pub(crate) const WM_ERASEBKGND: u32 = 0x0014;
pub(crate) const WM_SETCURSOR: u32 = 0x0020;
pub(crate) const WM_GETMINMAXINFO: u32 = 0x0024;
pub(crate) const WM_KEYDOWN: u32 = 0x0100;
pub(crate) const WM_CHAR: u32 = 0x0102;
pub(crate) const WM_TIMER: u32 = 0x0113;
pub(crate) const WM_MOUSEMOVE: u32 = 0x0200;
pub(crate) const WM_LBUTTONDOWN: u32 = 0x0201;
pub(crate) const WM_LBUTTONUP: u32 = 0x0202;
pub(crate) const WM_LBUTTONDBLCLK: u32 = 0x0203;
pub(crate) const WM_MOUSEWHEEL: u32 = 0x020A;
pub(crate) const WM_MOUSELEAVE: u32 = 0x02A3;
pub(crate) const WM_DROPFILES: u32 = 0x0233;
pub(crate) const WM_DPICHANGED: u32 = 0x02E0;
pub(crate) const WM_USER: u32 = 0x0400;
pub(crate) const WM_APP: u32 = 0x8000;
pub(crate) const WM_APP_PREVIEW_READY: u32 = WM_APP + 1;

pub(crate) const TME_LEAVE: u32 = 0x0002;
pub(crate) const SWP_NOMOVE: u32 = 0x0002;
pub(crate) const SWP_NOZORDER: u32 = 0x0004;
pub(crate) const SWP_NOACTIVATE: u32 = 0x0010;
pub(crate) const SM_CXSCREEN: i32 = 0;
pub(crate) const SM_CYSCREEN: i32 = 1;
pub(crate) const CF_UNICODETEXT: u32 = 13;

pub(crate) const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000;
pub(crate) const WS_VISIBLE: u32 = 0x1000_0000;
pub(crate) const CS_HREDRAW: u32 = 0x0002;
pub(crate) const CS_VREDRAW: u32 = 0x0001;
pub(crate) const CS_DBLCLKS: u32 = 0x0008;
pub(crate) const SW_SHOW: i32 = 5;
pub(crate) const CW_USEDEFAULT: i32 = -2_147_483_648;

pub(crate) const VK_BACK: usize = 0x08;
pub(crate) const VK_RETURN: usize = 0x0D;
pub(crate) const VK_CONTROL: i32 = 0x11;
pub(crate) const VK_SPACE: usize = 0x20;
pub(crate) const VK_ESCAPE: usize = 0x1B;
pub(crate) const VK_0: usize = 0x30;
pub(crate) const VK_1: usize = 0x31;
pub(crate) const VK_E: usize = 0x45;
pub(crate) const VK_F: usize = 0x46;
pub(crate) const VK_O: usize = 0x4F;
pub(crate) const VK_R: usize = 0x52;
pub(crate) const VK_V: usize = 0x56;

pub(crate) const IDC_ARROW: usize = 32512;
pub(crate) const IDC_IBEAM: usize = 32513;
pub(crate) const IDC_SIZEWE: usize = 32644;
pub(crate) const IDC_HAND: usize = 32649;

pub(crate) const SRCCOPY: u32 = 0x00CC_0020;
pub(crate) const BI_RGB: u32 = 0;
pub(crate) const DIB_RGB_COLORS: u32 = 0;
pub(crate) const TRANSPARENT: i32 = 1;
pub(crate) const CLEARTYPE_QUALITY: u32 = 5;
pub(crate) const FW_NORMAL: i32 = 400;
pub(crate) const FW_SEMIBOLD: i32 = 600;
pub(crate) const FW_BOLD: i32 = 700;

pub(crate) const DT_LEFT: u32 = 0x0000;
pub(crate) const DT_CENTER: u32 = 0x0001;
pub(crate) const DT_RIGHT: u32 = 0x0002;
pub(crate) const DT_VCENTER: u32 = 0x0004;
pub(crate) const DT_SINGLELINE: u32 = 0x0020;
pub(crate) const DT_NOPREFIX: u32 = 0x0800;
pub(crate) const DT_END_ELLIPSIS: u32 = 0x8000;

pub(crate) const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
pub(crate) const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
pub(crate) const OFN_NOCHANGEDIR: u32 = 0x0000_0008;
pub(crate) const OFN_OVERWRITEPROMPT: u32 = 0x0000_0002;

pub(crate) const CC_FULLOPEN: u32 = 0x0000_0002;
pub(crate) const CC_RGBINIT: u32 = 0x0000_0001;

// DWM attributes (resolved dynamically).
pub(crate) const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
pub(crate) const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
pub(crate) const DWMWA_BORDER_COLOR: u32 = 34;
pub(crate) const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;

pub(crate) const PM_REMOVE: u32 = 1;
pub(crate) const HTCLIENT: isize = 1;
pub(crate) const GWL_USERDATA: i32 = -21;

pub(crate) const IMAGE_ICON: u32 = 1;
pub(crate) const LR_DEFAULTCOLOR: u32 = 0x0000;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct POINT {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct RECT {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
pub(crate) struct MINMAXINFO {
    pub ptReserved: POINT,
    pub ptMaxSize: POINT,
    pub ptMaxPosition: POINT,
    pub ptMinTrackSize: POINT,
    pub ptMaxTrackSize: POINT,
}

#[repr(C)]
pub(crate) struct MSG {
    pub hwnd: HWND,
    pub message: u32,
    pub wParam: WPARAM,
    pub lParam: LPARAM,
    pub time: u32,
    pub pt: POINT,
}

#[repr(C)]
pub(crate) struct WNDCLASSEXW {
    pub cbSize: u32,
    pub style: u32,
    pub lpfnWndProc: Option<unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT>,
    pub cbClsExtra: i32,
    pub cbWndExtra: i32,
    pub hInstance: HINSTANCE,
    pub hIcon: HICON,
    pub hCursor: HCURSOR,
    pub hbrBackground: HBRUSH,
    pub lpszMenuName: *const u16,
    pub lpszClassName: *const u16,
    pub hIconSm: HICON,
}

#[repr(C)]
pub(crate) struct PAINTSTRUCT {
    pub hdc: HDC,
    pub fErase: i32,
    pub rcPaint: RECT,
    pub fRestore: i32,
    pub fIncUpdate: i32,
    pub rgbReserved: [u8; 32],
}

#[repr(C)]
pub(crate) struct BITMAPINFOHEADER {
    pub biSize: u32,
    pub biWidth: i32,
    pub biHeight: i32,
    pub biPlanes: u16,
    pub biBitCount: u16,
    pub biCompression: u32,
    pub biSizeImage: u32,
    pub biXPelsPerMeter: i32,
    pub biYPelsPerMeter: i32,
    pub biClrUsed: u32,
    pub biClrImportant: u32,
}

#[repr(C)]
pub(crate) struct BITMAPINFO {
    pub bmiHeader: BITMAPINFOHEADER,
    pub bmiColors: [u32; 1],
}

#[repr(C)]
struct OPENFILENAMEW {
    lStructSize: u32,
    hwndOwner: HWND,
    hInstance: HINSTANCE,
    lpstrFilter: *const u16,
    lpstrCustomFilter: *mut u16,
    nMaxCustFilter: u32,
    nFilterIndex: u32,
    lpstrFile: *mut u16,
    nMaxFile: u32,
    lpstrFileTitle: *mut u16,
    nMaxFileTitle: u32,
    lpstrInitialDir: *const u16,
    lpstrTitle: *const u16,
    Flags: u32,
    nFileOffset: u16,
    nFileExtension: u16,
    lpstrDefExt: *const u16,
    lCustData: isize,
    lpfnHook: *mut c_void,
    lpTemplateName: *const u16,
    pvReserved: *mut c_void,
    dwReserved: u32,
    FlagsEx: u32,
}

#[repr(C)]
struct CHOOSECOLORW {
    lStructSize: u32,
    hwndOwner: HWND,
    hInstance: HINSTANCE,
    rgbResult: u32,
    lpCustColors: *mut u32,
    Flags: u32,
    lCustData: isize,
    lpfnHook: *mut c_void,
    lpTemplateName: *const u16,
}

#[repr(C)]
pub(crate) struct TRACKMOUSEEVENT {
    pub cbSize: u32,
    pub dwFlags: u32,
    pub hwndTrack: HWND,
    pub dwHoverTime: u32,
}

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    pub(crate) fn GetModuleHandleW(name: *const u16) -> HINSTANCE;
    pub(crate) fn LoadLibraryW(name: *const u16) -> HINSTANCE;
    pub(crate) fn GetProcAddress(module: HINSTANCE, name: *const i8) -> *mut c_void;
    fn GlobalLock(hmem: *mut c_void) -> *mut c_void;
    fn GlobalUnlock(hmem: *mut c_void) -> i32;
}

#[link(name = "user32", kind = "raw-dylib")]
unsafe extern "system" {
    pub(crate) fn RegisterClassExW(wc: *const WNDCLASSEXW) -> u16;
    pub(crate) fn CreateWindowExW(
        ex_style: u32,
        class_name: *const u16,
        window_name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: HWND,
        menu: *mut c_void,
        instance: HINSTANCE,
        param: *mut c_void,
    ) -> HWND;
    pub(crate) fn DefWindowProcW(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT;
    pub(crate) fn ShowWindow(hwnd: HWND, cmd: i32) -> i32;
    pub(crate) fn UpdateWindow(hwnd: HWND) -> i32;
    pub(crate) fn DestroyWindow(hwnd: HWND) -> i32;
    pub(crate) fn PostQuitMessage(code: i32);
    pub(crate) fn GetMessageW(msg: *mut MSG, hwnd: HWND, min: u32, max: u32) -> i32;
    pub(crate) fn PeekMessageW(msg: *mut MSG, hwnd: HWND, min: u32, max: u32, rem: u32) -> i32;
    pub(crate) fn TranslateMessage(msg: *const MSG) -> i32;
    pub(crate) fn DispatchMessageW(msg: *const MSG) -> LRESULT;
    pub(crate) fn BeginPaint(hwnd: HWND, ps: *mut PAINTSTRUCT) -> HDC;
    pub(crate) fn EndPaint(hwnd: HWND, ps: *const PAINTSTRUCT) -> i32;
    pub(crate) fn InvalidateRect(hwnd: HWND, rect: *const RECT, erase: i32) -> i32;
    pub(crate) fn GetClientRect(hwnd: HWND, rect: *mut RECT) -> i32;
    pub(crate) fn SetWindowLongPtrW(hwnd: HWND, index: i32, val: isize) -> isize;
    pub(crate) fn GetWindowLongPtrW(hwnd: HWND, index: i32) -> isize;
    pub(crate) fn LoadCursorW(inst: HINSTANCE, name: *const u16) -> HCURSOR;
    pub(crate) fn SetCursor(cursor: HCURSOR) -> HCURSOR;
    pub(crate) fn LoadImageW(
        inst: HINSTANCE,
        name: *const u16,
        img_type: u32,
        cx: i32,
        cy: i32,
        load: u32,
    ) -> *mut c_void;
    pub(crate) fn DestroyIcon(icon: HICON) -> i32;
    pub(crate) fn SetCapture(hwnd: HWND) -> HWND;
    pub(crate) fn ReleaseCapture() -> i32;
    pub(crate) fn SetTimer(hwnd: HWND, id: usize, elapse: u32, cb: *mut c_void) -> usize;
    pub(crate) fn KillTimer(hwnd: HWND, id: usize) -> i32;
    pub(crate) fn GetKeyState(vk: i32) -> i16;
    pub(crate) fn GetSystemMetrics(n_index: i32) -> i32;
    pub(crate) fn DrawTextW(
        hdc: HDC,
        text: *const u16,
        len: i32,
        rect: *mut RECT,
        format: u32,
    ) -> i32;
    pub(crate) fn SetWindowTextW(hwnd: HWND, text: *const u16) -> i32;
    pub(crate) fn SetWindowPos(
        hwnd: HWND,
        after: HWND,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        flags: u32,
    ) -> i32;
    pub(crate) fn GetDC(hwnd: HWND) -> HDC;
    pub(crate) fn ReleaseDC(hwnd: HWND, hdc: HDC) -> i32;
    pub(crate) fn MessageBoxW(hwnd: HWND, text: *const u16, caption: *const u16, utype: u32)
    -> i32;
    pub(crate) fn PostMessageW(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> i32;
    pub(crate) fn SendMessageW(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT;
    pub(crate) fn ScreenToClient(hwnd: HWND, pt: *mut POINT) -> i32;
    pub(crate) fn TrackMouseEvent(tme: *mut TRACKMOUSEEVENT) -> i32;
    fn OpenClipboard(hwnd: HWND) -> i32;
    fn GetClipboardData(format: u32) -> *mut c_void;
    fn CloseClipboard() -> i32;
}

#[link(name = "gdi32", kind = "raw-dylib")]
unsafe extern "system" {
    pub(crate) fn CreateCompatibleDC(hdc: HDC) -> HDC;
    pub(crate) fn DeleteDC(hdc: HDC) -> i32;
    pub(crate) fn CreateDIBSection(
        hdc: HDC,
        bmi: *const BITMAPINFO,
        usage: u32,
        ppv_bits: *mut *mut c_void,
        h_section: *mut c_void,
        offset: u32,
    ) -> HBITMAP;
    pub(crate) fn SelectObject(hdc: HDC, obj: HGDIOBJ) -> HGDIOBJ;
    pub(crate) fn DeleteObject(obj: HGDIOBJ) -> i32;
    pub(crate) fn BitBlt(
        dest: HDC,
        dx: i32,
        dy: i32,
        w: i32,
        h: i32,
        src: HDC,
        sx: i32,
        sy: i32,
        rop: u32,
    ) -> i32;
    pub(crate) fn CreateFontW(
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strikeout: u32,
        charset: u32,
        out_prec: u32,
        clip_prec: u32,
        quality: u32,
        pitch_and_family: u32,
        face: *const u16,
    ) -> HFONT;
    pub(crate) fn SetBkMode(hdc: HDC, mode: i32) -> i32;
    pub(crate) fn SetTextColor(hdc: HDC, color: u32) -> u32;
    pub(crate) fn GetDeviceCaps(hdc: HDC, index: i32) -> i32;
    pub(crate) fn SaveDC(hdc: HDC) -> i32;
    pub(crate) fn RestoreDC(hdc: HDC, saved: i32) -> i32;
    pub(crate) fn IntersectClipRect(hdc: HDC, l: i32, t: i32, r: i32, b: i32) -> i32;
}

#[link(name = "shell32", kind = "raw-dylib")]
unsafe extern "system" {
    pub(crate) fn DragAcceptFiles(hwnd: HWND, accept: i32);
    pub(crate) fn DragQueryFileW(hdrop: HDROP, idx: u32, buf: *mut u16, cch: u32) -> u32;
    pub(crate) fn DragFinish(hdrop: HDROP);
}

#[link(name = "comdlg32", kind = "raw-dylib")]
unsafe extern "system" {
    fn GetOpenFileNameW(ofn: *mut OPENFILENAMEW) -> i32;
    fn GetSaveFileNameW(ofn: *mut OPENFILENAMEW) -> i32;
    fn ChooseColorW(cc: *mut CHOOSECOLORW) -> i32;
}

// =========================================================================
// RAII Wrappers — Zero GDI / USER Handle Leaks
// =========================================================================

pub(crate) struct OwnedDc(pub HDC);
impl Drop for OwnedDc {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { DeleteDC(self.0) };
            self.0 = ptr::null_mut();
        }
    }
}

pub(crate) struct OwnedBitmap(pub HBITMAP);
impl Drop for OwnedBitmap {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { DeleteObject(self.0) };
            self.0 = ptr::null_mut();
        }
    }
}

pub(crate) struct OwnedFont(pub HFONT);
impl Drop for OwnedFont {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { DeleteObject(self.0) };
            self.0 = ptr::null_mut();
        }
    }
}

pub(crate) struct OwnedIcon(pub HICON);
impl Drop for OwnedIcon {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { DestroyIcon(self.0) };
            self.0 = ptr::null_mut();
        }
    }
}

/// Strict RAII GDI clipping guard (`SaveDC` + `IntersectClipRect`, restored on `Drop`).
pub(crate) struct DcClipGuard {
    hdc: HDC,
    saved: i32,
}

impl DcClipGuard {
    pub(crate) fn new(hdc: HDC, x: i32, y: i32, w: i32, h: i32) -> Self {
        let saved = unsafe { SaveDC(hdc) };
        if saved != 0 {
            unsafe {
                IntersectClipRect(hdc, x, y, x + w.max(0), y + h.max(0));
            }
        }
        Self { hdc, saved }
    }
}

impl Drop for DcClipGuard {
    fn drop(&mut self) {
        if self.saved != 0 && !self.hdc.is_null() {
            unsafe { RestoreDC(self.hdc, self.saved) };
        }
    }
}

/// Reusable double-buffered 32-bit top-down DIBSection.
pub(crate) struct DibSurface {
    pub dc: OwnedDc,
    pub bmp: Option<OwnedBitmap>,
    old_obj: HGDIOBJ,
    pub bits: *mut u8,
    pub width: i32,
    pub height: i32,
}

impl DibSurface {
    pub(crate) fn new() -> Self {
        let dc = unsafe { CreateCompatibleDC(ptr::null_mut()) };
        Self {
            dc: OwnedDc(dc),
            bmp: None,
            old_obj: ptr::null_mut(),
            bits: ptr::null_mut(),
            width: 0,
            height: 0,
        }
    }

    pub(crate) fn ensure_size(&mut self, w: i32, h: i32) {
        let w = w.max(1);
        let h = h.max(1);
        if w == self.width && h == self.height && self.bmp.is_some() {
            return;
        }
        if !self.old_obj.is_null() {
            unsafe { SelectObject(self.dc.0, self.old_obj) };
            self.old_obj = ptr::null_mut();
        }
        self.bmp = None;

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: (w as u32) * (h as u32) * 4,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [0],
        };
        let mut raw_bits: *mut c_void = ptr::null_mut();
        let hbmp = unsafe {
            CreateDIBSection(
                self.dc.0,
                &bmi,
                DIB_RGB_COLORS,
                &mut raw_bits,
                ptr::null_mut(),
                0,
            )
        };
        if !hbmp.is_null() && !raw_bits.is_null() {
            self.old_obj = unsafe { SelectObject(self.dc.0, hbmp) };
            self.bmp = Some(OwnedBitmap(hbmp));
            self.bits = raw_bits as *mut u8;
            self.width = w;
            self.height = h;
        }
    }

    /// Returns mutable BGRA slice for rendering.
    pub(crate) fn pixels_mut(&mut self) -> &mut [u8] {
        let len = (self.width.max(0) as usize) * (self.height.max(0) as usize) * 4;
        if self.bits.is_null() || len == 0 {
            &mut []
        } else {
            unsafe { std::slice::from_raw_parts_mut(self.bits, len) }
        }
    }

    /// Returns immutable BGRA slice (for screenshot export).
    pub(crate) fn pixels(&self) -> &[u8] {
        let len = (self.width.max(0) as usize) * (self.height.max(0) as usize) * 4;
        if self.bits.is_null() || len == 0 {
            &[]
        } else {
            unsafe { std::slice::from_raw_parts(self.bits, len) }
        }
    }
}

impl Drop for DibSurface {
    fn drop(&mut self) {
        if !self.old_obj.is_null() && !self.dc.0.is_null() {
            unsafe { SelectObject(self.dc.0, self.old_obj) };
            self.old_obj = ptr::null_mut();
        }
        self.bmp = None;
    }
}

/// Cached ClearType `Segoe UI` fonts scaled for active DPI.
pub(crate) struct FontCache {
    dpi: u32,
    pub brand: OwnedFont,
    pub title: OwnedFont,
    pub body: OwnedFont,
    pub body_bold: OwnedFont,
    pub small: OwnedFont,
    pub small_bold: OwnedFont,
    pub mono: OwnedFont,
}

impl FontCache {
    pub(crate) fn new(dpi: u32) -> Self {
        let make = |px: i32, weight: i32, face: &str| -> OwnedFont {
            let h = -((px * dpi as i32 + 48) / 96).max(8);
            let wf = to_wide_z(face);
            OwnedFont(unsafe {
                CreateFontW(
                    h,
                    0,
                    0,
                    0,
                    weight,
                    0,
                    0,
                    0,
                    1,
                    0,
                    0,
                    CLEARTYPE_QUALITY,
                    0,
                    wf.as_ptr(),
                )
            })
        };
        Self {
            dpi,
            brand: make(15, FW_BOLD, "Segoe UI"),
            title: make(13, FW_SEMIBOLD, "Segoe UI"),
            body: make(13, FW_NORMAL, "Segoe UI"),
            body_bold: make(13, FW_SEMIBOLD, "Segoe UI"),
            small: make(11, FW_NORMAL, "Segoe UI"),
            small_bold: make(11, FW_SEMIBOLD, "Segoe UI"),
            mono: make(11, FW_NORMAL, "Consolas"),
        }
    }

    pub(crate) fn ensure_dpi(&mut self, dpi: u32) {
        if dpi != self.dpi {
            *self = Self::new(dpi);
        }
    }
}

pub(crate) fn to_wide_z(s: &str) -> Vec<u16> {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.push(0);
    v
}

pub(crate) fn draw_text_cleartype(
    hdc: HDC,
    font: HFONT,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    color_rgb: Rgb,
    flags: u32,
) {
    let old = unsafe { SelectObject(hdc, font) };
    unsafe {
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, color_rgb.to_colorref());
    }
    let wide: Vec<u16> = text.encode_utf16().collect();
    let mut rc = RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    };
    unsafe {
        DrawTextW(
            hdc,
            wide.as_ptr(),
            wide.len() as i32,
            &mut rc,
            flags | DT_NOPREFIX,
        );
        SelectObject(hdc, old);
    }
}

fn cached_user32() -> usize {
    static H: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *H.get_or_init(|| unsafe { LoadLibraryW(to_wide_z("user32.dll").as_ptr()) as usize })
}

fn cached_dwmapi() -> usize {
    static H: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *H.get_or_init(|| unsafe { LoadLibraryW(to_wide_z("dwmapi.dll").as_ptr()) as usize })
}

/// Enables Per-Monitor V2 DPI awareness dynamically (Win10 1703+ with graceful fallback).
pub(crate) fn enable_per_monitor_dpi() {
    unsafe {
        let user32 = cached_user32() as HINSTANCE;
        if !user32.is_null() {
            if let Ok(name) = CString::new("SetProcessDpiAwarenessContext") {
                let proc = GetProcAddress(user32, name.as_ptr());
                if !proc.is_null() {
                    type Fn = unsafe extern "system" fn(isize) -> i32;
                    let f: Fn = std::mem::transmute(proc);
                    // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 = -4
                    if f(-4) != 0 {
                        return;
                    }
                }
            }
            if let Ok(name) = CString::new("SetProcessDPIAware") {
                let proc = GetProcAddress(user32, name.as_ptr());
                if !proc.is_null() {
                    type Fn = unsafe extern "system" fn() -> i32;
                    let f: Fn = std::mem::transmute(proc);
                    let _ = f();
                }
            }
        }
    }
}

/// Queries per-window DPI dynamically (96 on older Windows).
pub(crate) fn query_window_dpi(hwnd: HWND) -> u32 {
    static FN_DPI: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    unsafe {
        let p = *FN_DPI.get_or_init(|| {
            let user32 = cached_user32() as HINSTANCE;
            if !user32.is_null()
                && let Ok(name) = CString::new("GetDpiForWindow")
            {
                return GetProcAddress(user32, name.as_ptr()) as usize;
            }
            0
        });
        if p != 0 {
            type Fn = unsafe extern "system" fn(HWND) -> u32;
            let f: Fn = std::mem::transmute(p);
            let d = f(hwnd);
            if d >= 72 {
                return d;
            }
        }
        let hdc = GetDC(hwnd);
        if !hdc.is_null() {
            let d = GetDeviceCaps(hdc, 88); // LOGPIXELSX
            ReleaseDC(hwnd, hdc);
            if d >= 72 {
                return d as u32;
            }
        }
        96
    }
}

/// Applies native Windows 11/10 DWM attributes dynamically (cached `OnceLock`, `BUG-GUI-17`).
pub(crate) fn apply_dwm_chrome(hwnd: HWND, dark_mode: bool, border_rgb: Rgb) {
    static FN_DWM: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    unsafe {
        let proc = *FN_DWM.get_or_init(|| {
            let dwm = cached_dwmapi() as HINSTANCE;
            if dwm.is_null() {
                return 0;
            }
            let Ok(name) = CString::new("DwmSetWindowAttribute") else {
                return 0;
            };
            GetProcAddress(dwm, name.as_ptr()) as usize
        });
        if proc == 0 {
            return;
        }
        type FnSetAttr = unsafe extern "system" fn(HWND, u32, *const c_void, u32) -> i32;
        let set_attr: FnSetAttr = std::mem::transmute(proc);

        let dark_val: i32 = if dark_mode { 1 } else { 0 };
        let _ = set_attr(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_val as *const _ as *const c_void,
            4,
        );
        // Rounded corners (DWMWCP_ROUND = 2) on Windows 11.
        let round: u32 = 2;
        let _ = set_attr(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &round as *const _ as *const c_void,
            4,
        );
        // Icy sky-blue / midnight border color on Windows 11.
        let border: u32 = border_rgb.to_colorref();
        let _ = set_attr(
            hwnd,
            DWMWA_BORDER_COLOR,
            &border as *const _ as *const c_void,
            4,
        );
        // Acrylic backdrop (DWMSBT_TRANSIENTWINDOW = 3) on Win11 22H2+.
        let backdrop: u32 = 3;
        let _ = set_attr(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &backdrop as *const _ as *const c_void,
            4,
        );
    }
}

pub(crate) fn open_file_dialog(hwnd: HWND) -> Option<PathBuf> {
    let filter_str = "All Media\0*.png;*.jpg;*.jpeg;*.bmp;*.tif;*.tiff;*.webp;*.gif;*.mp4;*.mkv;*.mov;*.avi;*.webm\0Images\0*.png;*.jpg;*.jpeg;*.bmp;*.tif;*.tiff;*.webp\0Animated GIF\0*.gif\0Videos\0*.mp4;*.mkv;*.mov;*.avi;*.webm\0All Files\0*.*\0\0";
    let filter: Vec<u16> = filter_str.encode_utf16().collect();
    let mut file_buf = vec![0u16; 4096];
    let title = to_wide_z("Open Image, GIF, or Video — Duotone Studio");

    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        hInstance: ptr::null_mut(),
        lpstrFilter: filter.as_ptr(),
        lpstrCustomFilter: ptr::null_mut(),
        nMaxCustFilter: 0,
        nFilterIndex: 1,
        lpstrFile: file_buf.as_mut_ptr(),
        nMaxFile: file_buf.len() as u32,
        lpstrFileTitle: ptr::null_mut(),
        nMaxFileTitle: 0,
        lpstrInitialDir: ptr::null(),
        lpstrTitle: title.as_ptr(),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        nFileOffset: 0,
        nFileExtension: 0,
        lpstrDefExt: ptr::null(),
        lCustData: 0,
        lpfnHook: ptr::null_mut(),
        lpTemplateName: ptr::null(),
        pvReserved: ptr::null_mut(),
        dwReserved: 0,
        FlagsEx: 0,
    };

    if unsafe { GetOpenFileNameW(&mut ofn) } != 0 {
        let end = file_buf.iter().position(|&c| c == 0).unwrap_or(0);
        Some(PathBuf::from(OsString::from_wide(&file_buf[..end])))
    } else {
        None
    }
}

pub(crate) fn save_file_dialog(hwnd: HWND, default_path: &Path) -> Option<PathBuf> {
    let filter_str = "Lossless PNG\0*.png\0Animated GIF\0*.gif\0Lossless MKV\0*.mkv\0Compat MP4\0*.mp4\0All Files\0*.*\0\0";
    let filter: Vec<u16> = filter_str.encode_utf16().collect();
    let mut file_buf = vec![0u16; 4096];
    let init_w: Vec<u16> = default_path.as_os_str().encode_wide().collect();
    let copy_len = init_w.len().min(file_buf.len() - 1);
    file_buf[..copy_len].copy_from_slice(&init_w[..copy_len]);
    let title = to_wide_z("Export Duotone Output");
    let ext_lower = default_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    let (filter_idx, def_ext_s) = match ext_lower.as_str() {
        "gif" => (2u32, "gif"),
        "mkv" => (3u32, "mkv"),
        "mp4" => (4u32, "mp4"),
        _ => (1u32, "png"),
    };
    let def_ext = to_wide_z(def_ext_s);

    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        hInstance: ptr::null_mut(),
        lpstrFilter: filter.as_ptr(),
        lpstrCustomFilter: ptr::null_mut(),
        nMaxCustFilter: 0,
        nFilterIndex: filter_idx,
        lpstrFile: file_buf.as_mut_ptr(),
        nMaxFile: file_buf.len() as u32,
        lpstrFileTitle: ptr::null_mut(),
        nMaxFileTitle: 0,
        lpstrInitialDir: ptr::null(),
        lpstrTitle: title.as_ptr(),
        Flags: OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR,
        nFileOffset: 0,
        nFileExtension: 0,
        lpstrDefExt: def_ext.as_ptr(),
        lCustData: 0,
        lpfnHook: ptr::null_mut(),
        lpTemplateName: ptr::null(),
        pvReserved: ptr::null_mut(),
        dwReserved: 0,
        FlagsEx: 0,
    };

    if unsafe { GetSaveFileNameW(&mut ofn) } != 0 {
        let end = file_buf.iter().position(|&c| c == 0).unwrap_or(0);
        Some(PathBuf::from(OsString::from_wide(&file_buf[..end])))
    } else {
        None
    }
}

pub(crate) fn choose_color_dialog(
    hwnd: HWND,
    initial: Rgb,
    custom_colors: &mut [u32; 16],
) -> Option<Rgb> {
    let mut cc = CHOOSECOLORW {
        lStructSize: std::mem::size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: hwnd,
        hInstance: ptr::null_mut(),
        rgbResult: initial.to_colorref(),
        lpCustColors: custom_colors.as_mut_ptr(),
        Flags: CC_FULLOPEN | CC_RGBINIT,
        lCustData: 0,
        lpfnHook: ptr::null_mut(),
        lpTemplateName: ptr::null(),
    };
    if unsafe { ChooseColorW(&mut cc) } != 0 {
        Some(Rgb::from_colorref(cc.rgbResult))
    } else {
        None
    }
}

/// Reads plain UTF-16 text from the Windows clipboard (for inline hex paste).
pub(crate) fn read_clipboard_text(hwnd: HWND) -> Option<String> {
    unsafe {
        if OpenClipboard(hwnd) == 0 {
            return None;
        }
        let mut out = None;
        let handle = GetClipboardData(CF_UNICODETEXT);
        if !handle.is_null() {
            let ptr = GlobalLock(handle) as *const u16;
            if !ptr.is_null() {
                let mut len = 0usize;
                while len < 64 && *ptr.add(len) != 0 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(ptr, len);
                out = Some(String::from_utf16_lossy(slice));
                GlobalUnlock(handle);
            }
        }
        CloseClipboard();
        out
    }
}

pub(crate) fn query_dropped_file(hdrop: HDROP) -> Option<PathBuf> {
    let len = unsafe { DragQueryFileW(hdrop, 0, ptr::null_mut(), 0) };
    let res = if len > 0 {
        let mut buf = vec![0u16; len as usize + 1];
        let copied = unsafe { DragQueryFileW(hdrop, 0, buf.as_mut_ptr(), buf.len() as u32) };
        if copied > 0 {
            Some(PathBuf::from(OsString::from_wide(&buf[..copied as usize])))
        } else {
            None
        }
    } else {
        None
    };
    unsafe { DragFinish(hdrop) };
    res
}

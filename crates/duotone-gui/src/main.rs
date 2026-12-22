#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod playback;
mod preview;
mod sdf_render;
mod theme;
mod win32;

use app::{SmokeOptions, StudioApp};
use std::ptr;
use win32::{
    BeginPaint, CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW,
    DispatchMessageW, DragAcceptFiles, EndPaint, GWL_USERDATA, GetClientRect, GetKeyState,
    GetMessageW, GetModuleHandleW, GetSystemMetrics, GetWindowLongPtrW, HTCLIENT, HWND, IDC_ARROW,
    IDC_SIZEWE, IMAGE_ICON, KillTimer, LPARAM, LR_DEFAULTCOLOR, LRESULT, LoadCursorW, LoadImageW,
    MINMAXINFO, MSG, OwnedIcon, PAINTSTRUCT, POINT, PostQuitMessage, RECT, RegisterClassExW,
    SM_CXSCREEN, SM_CYSCREEN, SW_SHOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, ScreenToClient,
    SetCursor, SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage, UpdateWindow, VK_0,
    VK_1, VK_BACK, VK_CONTROL, VK_E, VK_ESCAPE, VK_F, VK_O, VK_R, VK_RETURN, VK_SPACE, VK_V,
    WM_APP_PREVIEW_READY, WM_CHAR, WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_DROPFILES,
    WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSELEAVE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_SETCURSOR, WM_SIZE, WM_TIMER,
    WNDCLASSEXW, WPARAM, WS_OVERLAPPEDWINDOW, apply_dwm_chrome, enable_per_monitor_dpi,
    query_dropped_file, query_window_dpi, to_wide_z,
};

pub(crate) const TIMER_ID: usize = 1;

fn main() {
    enable_per_monitor_dpi();

    let args: Vec<String> = std::env::args().skip(1).collect();
    let smoke = SmokeOptions::from_args(&args);
    let app = Box::new(StudioApp::new(smoke.clone()));

    let hinst = unsafe { GetModuleHandleW(ptr::null()) };
    let class_name = to_wide_z("DuotoneStudioAeroClass");
    let title = to_wide_z(&format!(
        "Duotone Studio v{} — Frutiger Aero Edition",
        env!("CARGO_PKG_VERSION")
    ));

    #[allow(clippy::manual_dangling_ptr)]
    let icon_handle = unsafe {
        LoadImageW(
            hinst,
            1usize as *const u16,
            IMAGE_ICON,
            32,
            32,
            LR_DEFAULTCOLOR,
        )
    };
    let _owned_icon = if !icon_handle.is_null() {
        Some(OwnedIcon(icon_handle))
    } else {
        None
    };

    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
        lpfnWndProc: Some(wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinst,
        hIcon: icon_handle,
        hCursor: unsafe { LoadCursorW(ptr::null_mut(), IDC_ARROW as *const u16) },
        hbrBackground: ptr::null_mut(),
        lpszMenuName: ptr::null(),
        lpszClassName: class_name.as_ptr(),
        hIconSm: icon_handle,
    };

    unsafe {
        if RegisterClassExW(&wc) == 0 {
            return;
        }
    }

    let dpi = smoke.dpi_override.unwrap_or(96);
    let init_w = if smoke.dpi_override.is_some() {
        (1280 * dpi / 96) as i32
    } else {
        1340
    };
    let init_h = if smoke.dpi_override.is_some() {
        (820 * dpi / 96) as i32
    } else {
        840
    };

    let app_ptr = Box::into_raw(app);
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            init_w.min(2560),
            init_h.min(1440),
            ptr::null_mut(),
            ptr::null_mut(),
            hinst,
            app_ptr as *mut _,
        )
    };

    if hwnd.is_null() {
        unsafe { drop(Box::from_raw(app_ptr)) };
        return;
    }

    unsafe {
        (*app_ptr).attach_hwnd(hwnd);
        if smoke.dpi_override.is_none() {
            let actual_dpi = query_window_dpi(hwnd);
            (*app_ptr).set_dpi(actual_dpi);
            if actual_dpi != 96 && smoke.gui_bench_out.is_none() {
                let scr_w = GetSystemMetrics(SM_CXSCREEN).max(1280);
                let scr_h = GetSystemMetrics(SM_CYSCREEN).max(760);
                let tw = ((1280 * actual_dpi / 96) as i32).min(scr_w - 60).max(960);
                let th = ((820 * actual_dpi / 96) as i32).min(scr_h - 80).max(600);
                SetWindowPos(
                    hwnd,
                    ptr::null_mut(),
                    0,
                    0,
                    tw,
                    th,
                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
        apply_dwm_chrome(
            hwnd,
            (*app_ptr).theme.kind == theme::ThemeKind::DarkAero,
            (*app_ptr).theme.dwm_border,
        );
        DragAcceptFiles(hwnd, 1);

        if let Some(ref open_p) = smoke.open_path {
            (*app_ptr).open_media(open_p);
            if smoke.play
                && let Some(ref mut m) = (*app_ptr).media
            {
                m.playing = true;
            }
        } else if let Some(first_arg) = args.iter().find(|a| !a.starts_with("--")) {
            let p = std::path::PathBuf::from(first_arg);
            if p.is_file() {
                (*app_ptr).open_media(&p);
            }
        }

        // BUG-GUI-03 fix: event-driven timer — only armed when playback/export/toast/smoke needs ticks!
        (*app_ptr).sync_timer();

        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
    }

    let mut msg = MSG {
        hwnd: ptr::null_mut(),
        message: 0,
        wParam: 0,
        lParam: 0,
        time: 0,
        pt: POINT { x: 0, y: 0 },
    };

    unsafe {
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        drop(Box::from_raw(app_ptr));
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == 0x0081 {
        let cs = lp as *const CreateStructW;
        if !cs.is_null() {
            unsafe {
                SetWindowLongPtrW(hwnd, GWL_USERDATA, (*cs).lp_create_params as isize);
            }
        }
        return unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
    }

    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWL_USERDATA) as *mut StudioApp };
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
    }
    let app = unsafe { &mut *ptr };

    match msg {
        WM_ERASEBKGND => 1,
        WM_GETMINMAXINFO => {
            let mmi = lp as *mut MINMAXINFO;
            if !mmi.is_null() {
                // BUG-GUI-08 fix: scale minimum window track size by active DPI.
                let min_w = (920 * app.dpi as i32 + 48) / 96;
                let min_h = (600 * app.dpi as i32 + 48) / 96;
                unsafe {
                    (*mmi).ptMinTrackSize.x = min_w;
                    (*mmi).ptMinTrackSize.y = min_h;
                }
            }
            0
        }
        WM_SIZE => {
            let mut rc = RECT::default();
            unsafe { GetClientRect(hwnd, &mut rc) };
            app.win_w = rc.right - rc.left;
            app.win_h = rc.bottom - rc.top;
            app.invalidate();
            0
        }
        WM_DPICHANGED => {
            let new_dpi = (wp & 0xFFFF) as u32;
            app.set_dpi(new_dpi);
            // BUG-GUI-08 fix: adopt Windows-suggested window bounds for Per-Monitor V2 DPI moves.
            let suggested = lp as *const RECT;
            if !suggested.is_null() && app.smoke.dpi_override.is_none() {
                unsafe {
                    let r = &*suggested;
                    SetWindowPos(
                        hwnd,
                        ptr::null_mut(),
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
            0
        }
        WM_APP_PREVIEW_READY => {
            app.on_preview_ready();
            0
        }
        WM_PAINT => {
            let mut ps = unsafe { std::mem::zeroed::<PAINTSTRUCT>() };
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            if !hdc.is_null() {
                app.paint(hdc);
            }
            unsafe { EndPaint(hwnd, &ps) };
            0
        }
        WM_TIMER => {
            if wp == TIMER_ID {
                app.on_timer();
            }
            0
        }
        WM_SETCURSOR => {
            if (lp & 0xFFFF) == HTCLIENT {
                let x = app.hover_pos.0;
                let y = app.hover_pos.1;
                let cur = if !app.algo_picker_open && app.is_over_split(x, y) {
                    IDC_SIZEWE
                } else {
                    IDC_ARROW
                };
                unsafe { SetCursor(LoadCursorW(ptr::null_mut(), cur as *const u16)) };
                return 1;
            }
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        WM_MOUSEMOVE => {
            let x = (lp & 0xFFFF) as i16 as i32;
            let y = ((lp >> 16) & 0xFFFF) as i16 as i32;
            app.on_mouse_move(x, y);
            0
        }
        WM_MOUSELEAVE => {
            app.on_mouse_leave();
            0
        }
        WM_LBUTTONDOWN => {
            let x = (lp & 0xFFFF) as i16 as i32;
            let y = ((lp >> 16) & 0xFFFF) as i16 as i32;
            app.on_mouse_down(x, y);
            0
        }
        WM_LBUTTONUP => {
            app.on_mouse_up();
            0
        }
        WM_LBUTTONDBLCLK => {
            let x = (lp & 0xFFFF) as i16 as i32;
            let y = ((lp >> 16) & 0xFFFF) as i16 as i32;
            app.on_dblclick(x, y);
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp >> 16) & 0xFFFF) as i16;
            // BUG-GUI-07 fix: convert screen coords from lParam via ScreenToClient.
            let mut pt = POINT {
                x: (lp & 0xFFFF) as i16 as i32,
                y: ((lp >> 16) & 0xFFFF) as i16 as i32,
            };
            unsafe { ScreenToClient(hwnd, &mut pt) };
            app.on_wheel(pt.x, pt.y, delta);
            0
        }
        WM_DROPFILES => {
            if let Some(p) = query_dropped_file(wp as *mut _) {
                app.open_media(&p);
            }
            0
        }
        WM_CHAR => {
            if app.hex_edit.is_some() {
                let ch = char::from_u32(wp as u32);
                if let Some(c) = ch {
                    app.on_hex_char(c);
                }
            }
            0
        }
        WM_KEYDOWN => {
            let ctrl = unsafe { GetKeyState(VK_CONTROL) } < 0;
            if app.hex_edit.is_some() {
                if wp == VK_ESCAPE {
                    app.cancel_hex_edit();
                } else if wp == VK_RETURN {
                    app.commit_hex_edit();
                } else if wp == VK_BACK {
                    app.hex_backspace();
                } else if ctrl && wp == VK_V {
                    app.hex_paste_clipboard();
                }
                return 0;
            }
            if ctrl && wp == VK_O {
                if let Some(p) = win32::open_file_dialog(hwnd) {
                    app.open_media(&p);
                }
            } else if ctrl && wp == VK_E {
                app.start_export();
            } else if ctrl && wp == VK_R {
                app.reset_all();
            } else if wp == VK_SPACE {
                if let Some(ref mut m) = app.media {
                    m.toggle_play();
                    app.sync_timer();
                    app.invalidate();
                }
            } else if wp == VK_ESCAPE {
                app.algo_picker_open = false;
                app.on_mouse_up();
                app.invalidate();
            } else if wp == VK_0 || wp == VK_F {
                app.zoom_fit();
            } else if wp == VK_1 {
                app.zoom_1to1();
            }
            0
        }
        WM_CLOSE => {
            app.cancel_export();
            unsafe {
                KillTimer(hwnd, TIMER_ID);
                win32::DestroyWindow(hwnd);
            }
            0
        }
        WM_DESTROY => {
            app.shutdown_workers();
            unsafe {
                KillTimer(hwnd, TIMER_ID);
                SetWindowLongPtrW(hwnd, GWL_USERDATA, 0);
                PostQuitMessage(0);
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

#[repr(C)]
struct CreateStructW {
    lp_create_params: *mut std::ffi::c_void,
}

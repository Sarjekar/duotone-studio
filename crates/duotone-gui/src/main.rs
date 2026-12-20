#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod playback;
mod sdf_render;
mod theme;
mod win32;

use app::{SmokeOptions, StudioApp};
use std::ptr;
use win32::{
    BeginPaint, CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW,
    DispatchMessageW, DragAcceptFiles, EndPaint, GWL_USERDATA, GetClientRect, GetKeyState,
    GetMessageW, GetModuleHandleW, GetWindowLongPtrW, HTCLIENT, HWND, IDC_ARROW, IDC_SIZEWE,
    IMAGE_ICON, KillTimer, LPARAM, LR_DEFAULTCOLOR, LRESULT, LoadCursorW, LoadImageW, MINMAXINFO,
    MSG, OwnedIcon, PAINTSTRUCT, PostQuitMessage, RECT, RegisterClassExW, SW_SHOW, SetCursor,
    SetTimer, SetWindowLongPtrW, ShowWindow, TranslateMessage, UpdateWindow, VK_CONTROL, VK_E,
    VK_ESCAPE, VK_O, VK_R, VK_SPACE, WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_DROPFILES,
    WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_SETCURSOR, WM_SIZE, WM_TIMER, WNDCLASSEXW, WPARAM,
    WS_OVERLAPPEDWINDOW, WS_VISIBLE, apply_dwm_chrome, enable_per_monitor_dpi, query_dropped_file,
    query_window_dpi, to_wide_z,
};

const TIMER_ID: usize = 1;

fn main() {
    enable_per_monitor_dpi();

    let args: Vec<String> = std::env::args().skip(1).collect();
    let smoke = SmokeOptions::from_args(&args);
    let app = Box::new(StudioApp::new(smoke.clone()));

    let hinst = unsafe { GetModuleHandleW(ptr::null()) };
    let class_name = to_wide_z("DuotoneStudioAeroClass");
    let title = to_wide_z("Duotone Studio v1.0.0 — Frutiger Aero Edition");

    #[allow(clippy::manual_dangling_ptr)]
    let icon_handle = unsafe {
        LoadImageW(
            hinst,
            1usize as *const u16, // MAKEINTRESOURCEW(1)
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
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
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
        (*app_ptr).hwnd = hwnd;
        if smoke.dpi_override.is_none() {
            (*app_ptr).set_dpi(query_window_dpi(hwnd));
        }
        apply_dwm_chrome(
            hwnd,
            (*app_ptr).theme.kind == theme::ThemeKind::DarkAero,
            (*app_ptr).theme.dwm_border,
        );
        DragAcceptFiles(hwnd, 1);
        SetTimer(hwnd, TIMER_ID, 16, ptr::null_mut());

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

        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
    }

    let mut msg = MSG {
        hwnd: ptr::null_mut(),
        message: 0,
        wParam: 0,
        lParam: 0,
        time: 0,
        pt: win32::POINT { x: 0, y: 0 },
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
                unsafe {
                    (*mmi).ptMinTrackSize.x = 920;
                    (*mmi).ptMinTrackSize.y = 600;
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
                let cur = if app.is_over_split(x, y) {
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
            app.on_wheel(app.hover_pos.0, app.hover_pos.1, delta);
            0
        }
        WM_DROPFILES => {
            if let Some(p) = query_dropped_file(wp as *mut _) {
                app.open_media(&p);
            }
            0
        }
        WM_KEYDOWN => {
            let ctrl = unsafe { GetKeyState(VK_CONTROL) } < 0;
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
                    app.invalidate();
                }
            } else if wp == VK_ESCAPE {
                app.algo_picker_open = false;
                app.invalidate();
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
            unsafe {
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

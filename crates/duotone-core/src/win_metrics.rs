//! Isolated audited `unsafe` Win32 process memory & handle diagnostics for leak verification.

use std::ffi::c_void;

const GR_GDIOBJECTS: u32 = 0;
const GR_USEROBJECTS: u32 = 1;

#[repr(C)]
#[derive(Default)]
struct ProcessMemoryCountersEx {
    cb: u32,
    page_fault_count: u32,
    peak_working_set_size: usize,
    working_set_size: usize,
    quota_peak_paged_pool_usage: usize,
    quota_paged_pool_usage: usize,
    quota_peak_non_paged_pool_usage: usize,
    quota_non_paged_pool_usage: usize,
    pagefile_usage: usize,
    peak_pagefile_usage: usize,
    private_usage: usize,
}

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn GetProcessHandleCount(h_process: *mut c_void, count: *mut u32) -> i32;
    fn K32GetProcessMemoryInfo(
        h_process: *mut c_void,
        ppsmem_counters: *mut ProcessMemoryCountersEx,
        cb: u32,
    ) -> i32;
}

#[link(name = "user32", kind = "raw-dylib")]
unsafe extern "system" {
    fn GetGuiResources(h_process: *mut c_void, ui_flags: u32) -> u32;
}

/// Snapshot of process memory and OS handle counts.
#[derive(Clone, Copy, Debug, Default)]
pub struct ProcessMetrics {
    pub working_set_bytes: u64,
    pub private_bytes: u64,
    pub gdi_handles: u32,
    pub user_handles: u32,
    pub kernel_handles: u32,
}

impl ProcessMetrics {
    /// Captures current process RSS, Private Bytes, GDI, USER, and kernel handle counts.
    pub fn snapshot() -> Self {
        unsafe {
            let proc = GetCurrentProcess();
            let mut mc = ProcessMemoryCountersEx {
                cb: std::mem::size_of::<ProcessMemoryCountersEx>() as u32,
                ..Default::default()
            };
            let _ = K32GetProcessMemoryInfo(proc, &mut mc, mc.cb);
            let mut handles = 0u32;
            let _ = GetProcessHandleCount(proc, &mut handles);
            let gdi = GetGuiResources(proc, GR_GDIOBJECTS);
            let user = GetGuiResources(proc, GR_USEROBJECTS);
            Self {
                working_set_bytes: mc.working_set_size as u64,
                private_bytes: mc.private_usage as u64,
                gdi_handles: gdi,
                user_handles: user,
                kernel_handles: handles,
            }
        }
    }

    pub fn rss_mb(&self) -> f64 {
        self.working_set_bytes as f64 / (1024.0 * 1024.0)
    }
}

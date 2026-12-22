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

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct FileTime {
    low: u32,
    high: u32,
}

impl FileTime {
    fn to_u64(self) -> u64 {
        (self.low as u64) | ((self.high as u64) << 32)
    }
}

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn GetProcessHandleCount(h_process: *mut c_void, count: *mut u32) -> i32;
    fn GetProcessTimes(
        h_process: *mut c_void,
        creation: *mut FileTime,
        exit: *mut FileTime,
        kernel: *mut FileTime,
        user: *mut FileTime,
    ) -> i32;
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

/// Snapshot of process memory, CPU time, and OS handle counts.
#[derive(Clone, Copy, Debug, Default)]
pub struct ProcessMetrics {
    pub working_set_bytes: u64,
    pub peak_working_set_bytes: u64,
    pub private_bytes: u64,
    pub gdi_handles: u32,
    pub user_handles: u32,
    pub kernel_handles: u32,
    /// Total process CPU time (`kernel + user`) in 100-nanosecond ticks.
    pub cpu_100ns: u64,
}

impl ProcessMetrics {
    /// Captures current process RSS, Peak RSS, Private Bytes, CPU time, GDI, USER, and kernel handles.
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
            let mut ft_c = FileTime::default();
            let mut ft_e = FileTime::default();
            let mut ft_k = FileTime::default();
            let mut ft_u = FileTime::default();
            let _ = GetProcessTimes(proc, &mut ft_c, &mut ft_e, &mut ft_k, &mut ft_u);
            let gdi = GetGuiResources(proc, GR_GDIOBJECTS);
            let user = GetGuiResources(proc, GR_USEROBJECTS);
            Self {
                working_set_bytes: mc.working_set_size as u64,
                peak_working_set_bytes: mc.peak_working_set_size as u64,
                private_bytes: mc.private_usage as u64,
                gdi_handles: gdi,
                user_handles: user,
                kernel_handles: handles,
                cpu_100ns: ft_k.to_u64().saturating_add(ft_u.to_u64()),
            }
        }
    }

    pub fn rss_mb(&self) -> f64 {
        self.working_set_bytes as f64 / (1024.0 * 1024.0)
    }

    pub fn peak_rss_mb(&self) -> f64 {
        self.peak_working_set_bytes as f64 / (1024.0 * 1024.0)
    }

    pub fn cpu_time_ms(&self) -> f64 {
        self.cpu_100ns as f64 / 10_000.0
    }
}

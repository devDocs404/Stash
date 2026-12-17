//! Native process memory and module reporting for the prototype.

use std::ffi::c_void;
use std::mem::size_of;

use windows::Win32::Foundation::{HANDLE, HMODULE};
use windows::Win32::System::ProcessStatus::{
    EnumProcessModulesEx, GetModuleBaseNameW, K32GetProcessMemoryInfo, LIST_MODULES_ALL,
    PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2,
};
use windows::Win32::System::Threading::GetCurrentProcess;

#[derive(Debug, Clone, Copy)]
pub struct MemStats {
    pub working_set: usize,
    pub private_working_set: usize,
    pub private_bytes: usize,
}

pub fn mem_stats() -> Option<MemStats> {
    unsafe {
        let mut counters = PROCESS_MEMORY_COUNTERS_EX2::default();
        counters.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
        let ok = K32GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut counters as *mut PROCESS_MEMORY_COUNTERS_EX2 as *mut PROCESS_MEMORY_COUNTERS,
            size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
        );
        if !ok.as_bool() {
            return None;
        }
        Some(MemStats {
            working_set: counters.WorkingSetSize,
            private_working_set: counters.PrivateWorkingSetSize,
            private_bytes: counters.PrivateUsage,
        })
    }
}

pub fn loaded_modules() -> Vec<String> {
    unsafe {
        let process: HANDLE = GetCurrentProcess();
        let mut needed = 0u32;
        let _ = EnumProcessModulesEx(process, std::ptr::null_mut(), 0, &mut needed, LIST_MODULES_ALL);
        if needed == 0 {
            return Vec::new();
        }
        let count = (needed as usize / size_of::<HMODULE>()) + 8;
        let mut handles: Vec<HMODULE> = vec![HMODULE(std::ptr::null_mut()); count];
        if EnumProcessModulesEx(
            process,
            handles.as_mut_ptr(),
            (handles.len() * size_of::<HMODULE>()) as u32,
            &mut needed,
            LIST_MODULES_ALL,
        )
        .is_err()
        {
            return Vec::new();
        }
        let actual = (needed as usize / size_of::<HMODULE>()).min(handles.len());
        let mut names = Vec::with_capacity(actual);
        for handle in handles.into_iter().take(actual) {
            let mut buf = [0u16; 260];
            let len = GetModuleBaseNameW(process, Some(handle), &mut buf) as usize;
            if len > 0 {
                names.push(String::from_utf16_lossy(&buf[..len]));
            }
        }
        names
    }
}

/// Modules that would indicate a GPU graphics stack in the process.
pub fn graphics_modules() -> Vec<String> {
    let suspects = [
        "atio6axx", "atig6pxx", "amdxc", "amdvlk", "nvoglv", "nvd3dum", "nvwgf", "igd", "ig",
        "opengl32", "d3d11", "d3d12", "d3d9", "dxgi", "d2d1", "dwrite", "dcomp", "gdiplus",
        "vulkan", "libegl", "libgles",
    ];
    loaded_modules()
        .into_iter()
        .filter(|name| {
            let lower = name.to_ascii_lowercase();
            suspects
                .iter()
                .any(|s| lower.starts_with(s) || lower.contains(s))
        })
        .collect()
}

pub fn format_report(tag: &str, stats: MemStats) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    format!(
        "MEM tag={tag} working_set={:.2}MB ({} KB) private_working_set={:.2}MB ({} KB) private_bytes={:.2}MB ({} KB)",
        stats.working_set as f64 / MB,
        stats.working_set / 1024,
        stats.private_working_set as f64 / MB,
        stats.private_working_set / 1024,
        stats.private_bytes as f64 / MB,
        stats.private_bytes / 1024
    )
}

#[allow(dead_code)]
fn _keep_c_void(_: *mut c_void) {}

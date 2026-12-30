mod config;
mod font8x8;
mod hdr;
mod hooks;
mod overlay;
mod reflex;
mod ttf_font;
pub mod version_proxy;

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::core::PCSTR;
use windows::Win32::Foundation::HINSTANCE;
use windows::Win32::System::Environment::SetEnvironmentVariableA;
use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
use windows::Win32::System::SystemServices::DLL_PROCESS_ATTACH;
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

use crate::config::{init_config, log_line, log_path};

static INITIALIZED: AtomicBool = AtomicBool::new(false);

/// Enable Per-Monitor DPI Awareness V2 before SDL2/main() starts so 4K/HiDPI displays
/// render at true native physical resolution (e.g. 3840x2160) instead of Windows DPI-scaled 1440p!
unsafe fn enable_per_monitor_dpi_awareness() {
    let before_w = GetSystemMetrics(SM_CXSCREEN);
    let before_h = GetSystemMetrics(SM_CYSCREEN);

    let mut applied = "NONE";
    if let Ok(user32) = GetModuleHandleA(PCSTR(b"user32.dll\0".as_ptr())) {
        if let Some(p) = GetProcAddress(user32, PCSTR(b"SetProcessDpiAwarenessContext\0".as_ptr())) {
            type FnSetDpiCtx = unsafe extern "system" fn(isize) -> i32;
            let f: FnSetDpiCtx = std::mem::transmute(p);
            // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 = -4
            if f(-4) != 0 {
                applied = "PER_MONITOR_AWARE_V2";
            } else if f(-3) != 0 {
                applied = "PER_MONITOR_AWARE";
            }
        }
        if applied == "NONE" {
            if let Some(p) = GetProcAddress(user32, PCSTR(b"SetProcessDPIAware\0".as_ptr())) {
                type FnSetDpiAware = unsafe extern "system" fn() -> i32;
                let f: FnSetDpiAware = std::mem::transmute(p);
                if f() != 0 {
                    applied = "SYSTEM_DPI_AWARE";
                }
            }
        }
    }

    let after_w = GetSystemMetrics(SM_CXSCREEN);
    let after_h = GetSystemMetrics(SM_CYSCREEN);
    log_line(&format!(
        "DPI Awareness: {} (desktop {}x{} -> {}x{})",
        applied, before_w, before_h, after_w, after_h
    ));
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "system" fn DllMain(
    _hinst: HINSTANCE,
    reason: u32,
    _reserved: *mut c_void,
) -> i32 {
    if reason == DLL_PROCESS_ATTACH && !INITIALIZED.swap(true, Ordering::SeqCst) {
        // Clear old log on each launch
        let _ = std::fs::remove_file(log_path());
        log_line("=== SUPER-HEXAGON-OVERDRIVE v1.0.0 (16:9/21:9/32:9 + 4K + 240FPS + Reflex + HDR10 PQ) ===");

        // Enable true physical 4K/HiDPI resolution BEFORE SDL2 and game startup!
        enable_per_monitor_dpi_awareness();

        // Force FNA3D to use native D3D11 backend so DXGI HDR10 PQ works reliably
        let _ = SetEnvironmentVariableA(
            PCSTR(b"FNA3D_FORCE_DRIVER\0".as_ptr()),
            PCSTR(b"D3D11\0".as_ptr()),
        );
        log_line("Set FNA3D_FORCE_DRIVER=D3D11");

        let cfg = init_config();
        log_line(&format!("Loaded config: {:?}", cfg));

        hooks::install_all_hooks();
    }
    1
}

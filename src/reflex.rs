use std::ffi::c_void;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, AtomicUsize, Ordering};

use windows::core::{Interface, PCSTR};
use windows::Win32::Graphics::Direct3D11::ID3D11Device;
use windows::Win32::Graphics::Dxgi::IDXGIDevice1;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};

use crate::config::{log_line, update_config, ReflexMode};

// Official NVAPI interface query IDs (32-bit nvapi.dll)
const NVAPI_ID_INITIALIZE: u32 = 0x0150_E828;
const NVAPI_ID_D3D_SET_SLEEP_MODE: u32 = 0xAC1C_A9E0;
const NVAPI_ID_D3D_SLEEP: u32 = 0x852C_D1D2;
const NVAPI_ID_D3D_SET_LATENCY_MARKER: u32 = 0xD998_4C05;

pub const MARKER_SIMULATION_START: u32 = 0;
pub const MARKER_SIMULATION_END: u32 = 1;
pub const MARKER_RENDERSUBMIT_START: u32 = 2;
pub const MARKER_RENDERSUBMIT_END: u32 = 3;
pub const MARKER_PRESENT_START: u32 = 4;
pub const MARKER_PRESENT_END: u32 = 5;
pub const MARKER_INPUT_SAMPLE: u32 = 6;

type FnQueryInterface = unsafe extern "C" fn(u32) -> *const c_void;
type FnNvApiInitialize = unsafe extern "C" fn() -> i32;
type FnNvApiD3dSetSleepMode =
    unsafe extern "C" fn(*mut c_void, *const NvSetSleepModeParamsV1) -> i32;
type FnNvApiD3dSleep = unsafe extern "C" fn(*mut c_void) -> i32;
type FnNvApiD3dSetLatencyMarker =
    unsafe extern "C" fn(*mut c_void, *const NvLatencyMarkerParamsV1) -> i32;

#[repr(C)]
#[derive(Clone, Copy)]
struct NvSetSleepModeParamsV1 {
    version: u32,
    b_low_latency_mode: u8,
    b_low_latency_boost: u8,
    _pad0: [u8; 2],
    minimum_interval_us: u32,
    b_use_markers_to_optimize: u8,
    b_use_min_queue_time: u8,
    rsvd: [u8; 30],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct NvLatencyMarkerParamsV1 {
    version: u32,
    _pad0: u32,
    frame_id: u64,
    marker_type: u32,
    rsvd: [u8; 64],
    _pad1: u32,
}

static NVAPI_READY: AtomicBool = AtomicBool::new(false);
static NVAPI_AVAILABLE: AtomicBool = AtomicBool::new(false);
static MARKERS_OK: AtomicBool = AtomicBool::new(true);

static FN_SET_SLEEP_MODE: AtomicUsize = AtomicUsize::new(0);
static FN_SLEEP: AtomicUsize = AtomicUsize::new(0);
static FN_SET_MARKER: AtomicUsize = AtomicUsize::new(0);
static D3D11_DEV_RAW: AtomicUsize = AtomicUsize::new(0);

static APPLIED_MODE: AtomicI32 = AtomicI32::new(-1);
static FRAME_ID: AtomicU64 = AtomicU64::new(0);
static SIM_MARKED_THIS_FRAME: AtomicBool = AtomicBool::new(false);
static SLEEP_LOGGED: AtomicBool = AtomicBool::new(false);
static MARKER_LOGGED: AtomicBool = AtomicBool::new(false);

pub fn current_frame_id() -> u64 {
    FRAME_ID.load(Ordering::Relaxed)
}

/// Called on app->update(): marks SIMULATION_START + INPUT_SAMPLE at most ONCE per presented frame
/// so multi-tick catch-up loops never desync Reflex frame IDs.
pub unsafe fn mark_simulation_start_once(mode: ReflexMode) -> Option<u64> {
    if !SIM_MARKED_THIS_FRAME.swap(true, Ordering::Relaxed) {
        let fid = FRAME_ID.fetch_add(1, Ordering::Relaxed) + 1;
        set_marker(fid, MARKER_SIMULATION_START, mode);
        set_marker(fid, MARKER_INPUT_SAMPLE, mode);
        Some(fid)
    } else {
        None
    }
}

/// Reset per-frame simulation marker gate right after Present() finishes.
pub fn reset_frame_sim_gate() {
    SIM_MARKED_THIS_FRAME.store(false, Ordering::Relaxed);
}

/// Initialize NVIDIA Reflex via dynamic 32-bit nvapi.dll (safe no-op fallback on AMD/Intel).
pub unsafe fn init_for_device(device: &ID3D11Device, initial_mode: ReflexMode) {
    D3D11_DEV_RAW.store(device.as_raw() as usize, Ordering::SeqCst);

    if !NVAPI_READY.swap(true, Ordering::SeqCst) {
        if let Ok(hmod) = LoadLibraryA(PCSTR(b"nvapi.dll\0".as_ptr())) {
            if let Some(qi_ptr) = GetProcAddress(hmod, PCSTR(b"nvapi_QueryInterface\0".as_ptr())) {
                let qi: FnQueryInterface = std::mem::transmute(qi_ptr);
                let p_init = qi(NVAPI_ID_INITIALIZE);
                let p_set_mode = qi(NVAPI_ID_D3D_SET_SLEEP_MODE);
                let p_sleep = qi(NVAPI_ID_D3D_SLEEP);
                let p_marker = qi(NVAPI_ID_D3D_SET_LATENCY_MARKER);

                if !p_init.is_null() && !p_set_mode.is_null() && !p_sleep.is_null() {
                    let nv_init: FnNvApiInitialize = std::mem::transmute(p_init);
                    let st = nv_init();
                    if st == 0 {
                        FN_SET_SLEEP_MODE.store(p_set_mode as usize, Ordering::SeqCst);
                        FN_SLEEP.store(p_sleep as usize, Ordering::SeqCst);
                        FN_SET_MARKER.store(p_marker as usize, Ordering::SeqCst);
                        NVAPI_AVAILABLE.store(true, Ordering::SeqCst);
                        update_config(|c| c.reflex_nvapi_supported = true);
                        log_line("NVIDIA Reflex (nvapi.dll) initialized successfully!");
                    } else {
                        log_line(&format!(
                            "NVIDIA Reflex: NvAPI_Initialize returned {} (using DXGI low-latency fallback)",
                            st
                        ));
                    }
                } else {
                    log_line("NVIDIA Reflex: Reflex entrypoints not exported by nvapi.dll (using DXGI fallback)");
                }
            }
        } else {
            log_line("NVIDIA Reflex: nvapi.dll not found (non-NVIDIA GPU; using DXGI MaxFrameLatency=1 fallback)");
        }
    }

    APPLIED_MODE.store(-1, Ordering::SeqCst);
    apply_mode(initial_mode);
}

/// Apply NVIDIA Reflex mode (OFF / ON / ON + BOOST) + DXGI MaxFrameLatency live.
pub unsafe fn apply_mode(mode: ReflexMode) {
    let dev_raw = D3D11_DEV_RAW.load(Ordering::Acquire) as *mut c_void;
    if dev_raw.is_null() {
        return;
    }

    let mode_i = mode as i32;
    if APPLIED_MODE.swap(mode_i, Ordering::SeqCst) == mode_i {
        return;
    }

    // 1. Always configure DXGI Maximum Frame Latency (works on NVIDIA, AMD, and Intel!)
    if let Some(dev_ref) = ID3D11Device::from_raw_borrowed(&dev_raw) {
        if let Ok(dxgi_dev1) = dev_ref.cast::<IDXGIDevice1>() {
            let max_lat = match mode {
                ReflexMode::Off => 3,
                ReflexMode::On | ReflexMode::OnBoost => 1,
            };
            let _ = dxgi_dev1.SetMaximumFrameLatency(max_lat);
        }
    }

    // 2. Configure real NVIDIA Reflex Low Latency via NVAPI if supported
    if !NVAPI_AVAILABLE.load(Ordering::Acquire) {
        log_line(&format!(
            "Low Latency mode set to {} (DXGI MaxFrameLatency={})",
            mode.label(),
            if mode == ReflexMode::Off { 3 } else { 1 }
        ));
        return;
    }

    let fn_ptr = FN_SET_SLEEP_MODE.load(Ordering::Acquire);
    if fn_ptr == 0 {
        return;
    }

    let params = NvSetSleepModeParamsV1 {
        version: (size_of::<NvSetSleepModeParamsV1>() as u32) | (1 << 16),
        b_low_latency_mode: if mode != ReflexMode::Off { 1 } else { 0 },
        b_low_latency_boost: if mode == ReflexMode::OnBoost { 1 } else { 0 },
        _pad0: [0; 2],
        minimum_interval_us: 0, // Let our 240+ FPS frame timer handle frame rate cap
        b_use_markers_to_optimize: if mode != ReflexMode::Off { 1 } else { 0 },
        b_use_min_queue_time: 0,
        rsvd: [0; 30],
    };

    let set_sleep_mode: FnNvApiD3dSetSleepMode = std::mem::transmute(fn_ptr);
    let status = set_sleep_mode(dev_raw, &params);
    if status == 0 {
        log_line(&format!(
            "NVIDIA Reflex ACTIVE: mode={} (NvAPI_D3D_SetSleepMode=NVAPI_OK)",
            mode.label()
        ));
    } else {
        log_line(&format!(
            "NVIDIA Reflex: NvAPI_D3D_SetSleepMode({}) returned status {}",
            mode.label(),
            status
        ));
    }
}

/// Invoke NvAPI_D3D_Sleep right before input sampling & simulation when Reflex is ON / ON + BOOST.
pub unsafe fn sleep_if_enabled(mode: ReflexMode) {
    if mode == ReflexMode::Off || !NVAPI_AVAILABLE.load(Ordering::Relaxed) {
        return;
    }
    let dev_raw = D3D11_DEV_RAW.load(Ordering::Relaxed) as *mut c_void;
    let fn_ptr = FN_SLEEP.load(Ordering::Relaxed);
    if dev_raw.is_null() || fn_ptr == 0 {
        return;
    }
    let nv_sleep: FnNvApiD3dSleep = std::mem::transmute(fn_ptr);
    let st = nv_sleep(dev_raw);
    if !SLEEP_LOGGED.swap(true, Ordering::Relaxed) {
        log_line(&format!("NVIDIA Reflex first NvAPI_D3D_Sleep status={}", st));
    }
}

/// Emit official NVIDIA Reflex pipeline latency markers (SIMULATION / INPUT_SAMPLE / RENDERSUBMIT / PRESENT).
pub unsafe fn set_marker(frame_id: u64, marker_type: u32, mode: ReflexMode) {
    if mode == ReflexMode::Off
        || !NVAPI_AVAILABLE.load(Ordering::Relaxed)
        || !MARKERS_OK.load(Ordering::Relaxed)
    {
        return;
    }
    let dev_raw = D3D11_DEV_RAW.load(Ordering::Relaxed) as *mut c_void;
    let fn_ptr = FN_SET_MARKER.load(Ordering::Relaxed);
    if dev_raw.is_null() || fn_ptr == 0 {
        return;
    }

    let params = NvLatencyMarkerParamsV1 {
        version: (size_of::<NvLatencyMarkerParamsV1>() as u32) | (1 << 16),
        _pad0: 0,
        frame_id,
        marker_type,
        rsvd: [0; 64],
        _pad1: 0,
    };
    let set_fn: FnNvApiD3dSetLatencyMarker = std::mem::transmute(fn_ptr);
    let st = set_fn(dev_raw, &params);
    if st == 0 {
        if !MARKER_LOGGED.swap(true, Ordering::Relaxed) {
            log_line(&format!(
                "NVIDIA Reflex first NvAPI_D3D_SetLatencyMarker(type={}) status=0 (NVAPI_OK)",
                marker_type
            ));
        }
    } else if frame_id <= 3 {
        // Log once and disable markers if an old driver rejects the struct version
        log_line(&format!(
            "NVIDIA Reflex: NvAPI_D3D_SetLatencyMarker(type={}) returned {}, disabling markers",
            marker_type, st
        ));
        MARKERS_OK.store(false, Ordering::Relaxed);
    }
}

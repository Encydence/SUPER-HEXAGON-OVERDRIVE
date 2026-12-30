use std::ffi::{c_char, c_int, c_void, CStr};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering};

use windows::core::PCSTR;
use windows::Win32::Foundation::{HMODULE, POINT, RECT};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::LibraryLoader::GetModuleHandleA;
use windows::Win32::System::Memory::{
    VirtualAlloc, VirtualProtect, MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE,
    PAGE_PROTECTION_FLAGS, PAGE_READWRITE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    ClipCursor, GetClientRect, GetForegroundWindow, GetSystemMetrics, IsIconic, SM_CXSCREEN,
    SM_CYSCREEN,
};

use crate::config::{get_config, log_line, update_config, DisplayMode, WidescreenMode};
use crate::hdr::{
    get_active_render_size, get_game_hwnd, hooked_create_dxgi_factory1,
    set_orig_create_dxgi_factory1,
};
use crate::overlay::{handle_key, is_visible, OverlayAction};
use crate::reflex::{self, MARKER_SIMULATION_END};

// Exact RVAs in SuperHexagon.exe (2022 FNA3D Steam build, ImageBase = 0x00400000)
const RVA_DRAW_UI_BOXES: usize = 0x005DD0;
const RVA_DRAW_UI_TEXT: usize = 0x007B50;
const RVA_MAIN_PUSH_SIZE: usize = 0x02DE88;
const RVA_GRAPHICS_INIT: usize = 0x01F9F0;
const RVA_UPDATE_SCREEN_SCALE: usize = 0x024610;
const RVA_PLAYER_INPUT: usize = 0x024B70;
const RVA_BLACK_BARS: usize = 0x02FFF4;
const RVA_BLACK_BARS_END: usize = 0x030128;
const RVA_APP_UPDATE: usize = 0x031000;
const RVA_WINDOW_RESIZED: usize = 0x0310E0;
const RVA_ROUND_TENTH: usize = 0x031140;
const RVA_FNA3D_GET_DRAWABLE_SIZE: usize = 0x04D2F0;
const RVA_FNA3D_RESET_BACKBUFFER: usize = 0x04D790;
const RVA_APP_WINDOW_GLOBAL: usize = 0x15ED28;

// SDL2 constants
const SDL_WINDOW_FULLSCREEN_DESKTOP: u32 = 0x0000_1001;
const SDL_WINDOW_RESIZABLE: u32 = 0x0000_0020;
const SDL_WINDOWPOS_CENTERED: c_int = 0x2FFF_0000u32 as c_int;
const SDL_WINDOWEVENT: u32 = 0x0200;
const SDL_WINDOWEVENT_FOCUS_GAINED: u8 = 12;
const SDL_WINDOWEVENT_FOCUS_LOST: u8 = 13;
const SDL_WINDOWEVENT_MINIMIZED: u8 = 4;
const SDL_KEYDOWN: u32 = 0x0300;
const SDL_KEYUP: u32 = 0x0301;
const SDL_TEXTINPUT: u32 = 0x0303;
const SDL_MOUSEMOTION: u32 = 0x0400;
const SDL_MOUSEBUTTONDOWN: u32 = 0x0401;
const SDL_MOUSEBUTTONUP: u32 = 0x0402;
const SDL_MOUSEWHEEL: u32 = 0x0403;

// Original function pointers (IAT + Trampolines)
static EXE_BASE: AtomicUsize = AtomicUsize::new(0);
static SDL_WINDOW: AtomicUsize = AtomicUsize::new(0);
static APP_PTR: AtomicUsize = AtomicUsize::new(0);
static STARTUP_APPLIED: AtomicBool = AtomicBool::new(false);
static BARS_PATCHED: AtomicBool = AtomicBool::new(false);
static LAST_APPLIED_FPS: AtomicI32 = AtomicI32::new(0);

static ORIG_SDL_CREATE_WINDOW: AtomicUsize = AtomicUsize::new(0);
static ORIG_SDL_SET_WINDOW_POS: AtomicUsize = AtomicUsize::new(0);
static ORIG_SDL_SET_WINDOW_SIZE: AtomicUsize = AtomicUsize::new(0);
static ORIG_SDL_SET_WINDOW_FS: AtomicUsize = AtomicUsize::new(0);
static ORIG_SDL_POLL_EVENT: AtomicUsize = AtomicUsize::new(0);
static ORIG_SDL_LOAD_FUNCTION: AtomicUsize = AtomicUsize::new(0);
static ORIG_SDL_SHOW_CURSOR: AtomicUsize = AtomicUsize::new(0);

static TRAMP_GRAPHICS_INIT: AtomicUsize = AtomicUsize::new(0);
static TRAMP_UPDATE_SCALE: AtomicUsize = AtomicUsize::new(0);
static TRAMP_GET_DRAWABLE_SIZE: AtomicUsize = AtomicUsize::new(0);
static TRAMP_APP_UPDATE: AtomicUsize = AtomicUsize::new(0);
static TRAMP_PLAYER_INPUT: AtomicUsize = AtomicUsize::new(0);
static TRAMP_DRAW_UI_BOXES: AtomicUsize = AtomicUsize::new(0);
static TRAMP_DRAW_UI_TEXT: AtomicUsize = AtomicUsize::new(0);

// Cursor confinement & visibility state (only accessed on SDL main thread)
static mut CURSOR_CLIPPED: bool = false;
static mut LAST_CURSOR_VISIBLE: i32 = -1;

// Sub-degree player angle accumulator so left (+angle) and right (-angle) turning
// are 100% symmetrical and exact (540 deg/sec) at any FPS (60/120/144/240/360/500/1000).
static mut PLAYER_ANGLE_ACC: f64 = 0.0;
static mut LAST_PLAYER_TARGET: i32 = -1;
static mut LAST_TURN_DIR: i32 = 0;

// Calling convention typedefs
type FnSdlCreateWindow =
    unsafe extern "C" fn(*const c_char, c_int, c_int, c_int, c_int, u32) -> *mut c_void;
type FnSdlSetWindowPos = unsafe extern "C" fn(*mut c_void, c_int, c_int);
type FnSdlSetWindowSize = unsafe extern "C" fn(*mut c_void, c_int, c_int);
type FnSdlSetWindowFs = unsafe extern "C" fn(*mut c_void, u32) -> c_int;
type FnSdlPollEvent = unsafe extern "C" fn(*mut u8) -> c_int;
type FnSdlLoadFunction = unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void;
type FnSdlShowCursor = unsafe extern "C" fn(c_int) -> c_int;

type FnGraphicsInit = unsafe extern "fastcall" fn(*mut u8, usize, *mut u8);
type FnUpdateScale = unsafe extern "fastcall" fn(*mut u8, usize, *mut u8, i32, i32, i32);
type FnDrawUi = unsafe extern "fastcall" fn(*mut u8, usize, *mut u8, *mut u8);
type FnAppUpdate = unsafe extern "fastcall" fn(*mut u8, usize);
type FnWindowResized = unsafe extern "fastcall" fn(*mut u8, usize, i32, i32);
type FnGetDrawableSize = unsafe extern "C" fn(*mut c_void, *mut i32, *mut i32);
type FnResetBackbuffer = unsafe extern "C" fn(*mut c_void, *mut c_void);

#[repr(C)]
struct SdlKeyboardEvent {
    ev_type: u32,
    timestamp: u32,
    window_id: u32,
    state: u8,
    repeat: u8,
    _pad2: u8,
    _pad3: u8,
    scancode: i32,
    sym: i32,
    keymod: u16,
    _unused: u32,
}

/// Returns true when the game is currently displaying the Main Title Screen
/// (exact same condition as 0x42FFBA + 0x407B86..0x407BCE for drawing "ESC - QUIT").
pub unsafe fn is_on_main_menu() -> bool {
    let app = APP_PTR.load(Ordering::Relaxed) as *const u8;
    if app.is_null() {
        return false;
    }
    let flash_timer = *(app.add(0x15C) as *const f32);
    let game_state = *(app.add(0x54B4) as *const i32);
    let menu_screen = *(app.add(0x54F0) as *const i32);
    let fade_val = *(app.add(0x188) as *const f32);
    let intro_radius = *(app.add(0x190) as *const i32);
    flash_timer <= 0.0 && game_state == -1 && menu_screen == 0 && fade_val > 1.0 && intro_radius >= 300
}

/// Patch a named import in a 32-bit PE module's IAT.
unsafe fn hook_iat(module_base: usize, dll_match: &str, fn_name: &str, hook_fn: usize) -> Option<usize> {
    let dos = module_base as *const u8;
    if *(dos as *const u16) != 0x5A4D {
        return None;
    }
    let e_lfanew = *(dos.add(0x3C) as *const u32) as usize;
    let nt = dos.add(e_lfanew);
    if *(nt as *const u32) != 0x0000_4550 {
        return None;
    }
    let imp_rva = *(nt.add(24 + 96 + 8) as *const u32) as usize;
    if imp_rva == 0 {
        return None;
    }

    let mut desc = dos.add(imp_rva);
    loop {
        let orig_first_thunk = *(desc as *const u32) as usize;
        let name_rva = *(desc.add(12) as *const u32) as usize;
        let first_thunk = *(desc.add(16) as *const u32) as usize;
        if name_rva == 0 {
            break;
        }
        let dll_cstr = CStr::from_ptr(dos.add(name_rva) as *const c_char);
        if let Ok(dll_str) = dll_cstr.to_str() {
            if dll_str.eq_ignore_ascii_case(dll_match) {
                let mut oft = dos.add(if orig_first_thunk != 0 {
                    orig_first_thunk
                } else {
                    first_thunk
                }) as *const u32;
                let mut ft = dos.add(first_thunk) as *mut usize;
                while *oft != 0 {
                    let entry = *oft;
                    if (entry & 0x8000_0000) == 0 {
                        let name_ptr = dos.add(entry as usize + 2) as *const c_char;
                        if let Ok(cur_name) = CStr::from_ptr(name_ptr).to_str() {
                            if cur_name == fn_name {
                                let mut old_prot = PAGE_PROTECTION_FLAGS(0);
                                if VirtualProtect(
                                    ft as *const c_void,
                                    4,
                                    PAGE_READWRITE,
                                    &mut old_prot,
                                )
                                .is_ok()
                                {
                                    let orig = *ft;
                                    *ft = hook_fn;
                                    let _ = VirtualProtect(
                                        ft as *const c_void,
                                        4,
                                        old_prot,
                                        &mut old_prot,
                                    );
                                    return Some(orig);
                                }
                            }
                        }
                    }
                    oft = oft.add(1);
                    ft = ft.add(1);
                }
            }
        }
        desc = desc.add(20);
    }
    None
}

/// Install a clean 5-byte x86-32 JMP detour with an executable trampoline, verifying prologue bytes first.
unsafe fn install_trampoline(target: usize, expected: &[u8], hook_fn: usize) -> Option<usize> {
    let steal = expected.len();
    if steal < 5 {
        return None;
    }
    let cur = std::slice::from_raw_parts(target as *const u8, steal);
    if cur != expected {
        log_line(&format!(
            "Prologue mismatch at 0x{:08X}: got {:02X?}, expected {:02X?}",
            target, cur, expected
        ));
        return None;
    }

    let tramp = VirtualAlloc(
        None,
        64,
        MEM_COMMIT | MEM_RESERVE,
        PAGE_EXECUTE_READWRITE,
    ) as *mut u8;
    if tramp.is_null() {
        return None;
    }

    ptr::copy_nonoverlapping(target as *const u8, tramp, steal);
    let jmp_back_from = tramp as usize + steal;
    let jmp_back_to = target + steal;
    let rel_back = (jmp_back_to as isize - (jmp_back_from as isize + 5)) as i32;
    *tramp.add(steal) = 0xE9;
    ptr::copy_nonoverlapping(rel_back.to_le_bytes().as_ptr(), tramp.add(steal + 1), 4);

    let mut old_prot = PAGE_PROTECTION_FLAGS(0);
    if VirtualProtect(target as *const c_void, steal, PAGE_EXECUTE_READWRITE, &mut old_prot).is_err()
    {
        return None;
    }
    let dst = target as *mut u8;
    let rel_hook = (hook_fn as isize - (target as isize + 5)) as i32;
    *dst = 0xE9;
    ptr::copy_nonoverlapping(rel_hook.to_le_bytes().as_ptr(), dst.add(1), 4);
    for i in 5..steal {
        *dst.add(i) = 0x90;
    }
    let _ = VirtualProtect(target as *const c_void, steal, old_prot, &mut old_prot);
    Some(tramp as usize)
}

/// Enable or disable the black pillarbox/letterbox bar draw code at RVA 0x02FFF4.
pub unsafe fn apply_black_bar_patch(remove_bars: bool) {
    let base = EXE_BASE.load(Ordering::SeqCst);
    if base == 0 {
        return;
    }
    let addr = base + RVA_BLACK_BARS;
    let orig_bytes: [u8; 5] = [0x6A, 0x00, 0x6A, 0x00, 0x6A];
    let rel = ((RVA_BLACK_BARS_END - (RVA_BLACK_BARS + 5)) as i32).to_le_bytes();
    let jmp_bytes: [u8; 5] = [0xE9, rel[0], rel[1], rel[2], rel[3]];

    let cur = std::slice::from_raw_parts(addr as *const u8, 5);
    if cur != orig_bytes && cur != jmp_bytes {
        log_line(&format!("Black bars signature mismatch at 0x{:08X}: {:02X?}", addr, cur));
        return;
    }

    let want = if remove_bars { jmp_bytes } else { orig_bytes };
    if cur == want {
        BARS_PATCHED.store(remove_bars, Ordering::SeqCst);
        return;
    }
    let mut old_prot = PAGE_PROTECTION_FLAGS(0);
    if VirtualProtect(addr as *const c_void, 5, PAGE_EXECUTE_READWRITE, &mut old_prot).is_ok() {
        ptr::copy_nonoverlapping(want.as_ptr(), addr as *mut u8, 5);
        let _ = VirtualProtect(addr as *const c_void, 5, old_prot, &mut old_prot);
        BARS_PATCHED.store(remove_bars, Ordering::SeqCst);
        log_line(&format!(
            "Black pillarbox/letterbox bars: {}",
            if remove_bars { "REMOVED" } else { "RESTORED (VANILLA)" }
        ));
    }
}

/// Remove vanilla 0.1 quantization in RVA 0x031140 so delta-time speed scaling is 100% exact at 120/144/240/360/500+ FPS!
unsafe fn patch_deltatime_precision(base: usize) {
    let addr = base + RVA_ROUND_TENTH;
    let expected: [u8; 8] = [0x55, 0x8B, 0xEC, 0xF3, 0x0F, 0x10, 0x45, 0x08];
    let cur = std::slice::from_raw_parts(addr as *const u8, 8);
    if cur != expected {
        log_line(&format!("round_to_tenth mismatch at 0x{:08X}: {:02X?}", addr, cur));
        return;
    }
    // fld dword ptr [esp + 4]; ret; nop; nop; nop
    let patch: [u8; 8] = [0xD9, 0x44, 0x24, 0x04, 0xC3, 0x90, 0x90, 0x90];
    let mut old_prot = PAGE_PROTECTION_FLAGS(0);
    if VirtualProtect(addr as *const c_void, 8, PAGE_EXECUTE_READWRITE, &mut old_prot).is_ok() {
        ptr::copy_nonoverlapping(patch.as_ptr(), addr as *mut u8, 8);
        let _ = VirtualProtect(addr as *const c_void, 8, old_prot, &mut old_prot);
        log_line("Patched round_to_tenth (0x031140) for exact high-FPS delta-time precision");
    }
}

/// Apply target FPS cap to AppWindow::tick_interval (AppWindow + 0x98) and app timing fields.
pub unsafe fn apply_target_fps_now() {
    let base = EXE_BASE.load(Ordering::SeqCst);
    if base == 0 {
        return;
    }
    let fps = get_config().target_fps.clamp(60, 1000);
    let app_win = *(base.wrapping_add(RVA_APP_WINDOW_GLOBAL) as *const *mut u8);
    if !app_win.is_null() {
        let perf_freq = *(app_win.add(0x4C8) as *const u64);
        if perf_freq > 0 {
            let tick_interval = (perf_freq / fps as u64).max(1);
            *(app_win.add(0x98) as *mut u64) = tick_interval;
            if LAST_APPLIED_FPS.swap(fps, Ordering::SeqCst) != fps {
                log_line(&format!(
                    "Applied FPS cap: {} FPS (perf_freq={}, tick_interval={})",
                    fps, perf_freq, tick_interval
                ));
            }
        }
    }
}

/// Hook on app->update() (RVA 0x031000, __thiscall):
/// - Paces frame start with NVIDIA Reflex Sleep + official latency markers
/// - Keeps AppWindow tick_interval & app fixed-dt synced to TargetFPS (default 240 FPS)
/// - Preserves exact fractional remainder in the 60Hz tick accumulator ([app + 0x2930]) so gameplay speed is 100% vanilla-accurate at any FPS!
unsafe extern "fastcall" fn hooked_app_update(app: *mut u8, _edx: usize) {
    let cfg = get_config();
    let fps = cfg.target_fps.clamp(60, 1000);
    if LAST_APPLIED_FPS.load(Ordering::Relaxed) != fps {
        apply_target_fps_now();
    }

    // NVIDIA Reflex: emit SIMULATION_START + INPUT_SAMPLE once per presented frame
    let sim_fid = reflex::mark_simulation_start_once(cfg.reflex_mode);

    // Sync app's internal target FPS & per-tick dt so vanilla 60Hz tick accumulator activates when fps != 60
    *(app.add(0x40CC8) as *mut i32) = fps;
    *(app.add(0x40CD0) as *mut f64) = 1.0 / (fps as f64);

    let prev_acc = *(app.add(0x2930) as *const f64);
    let dt = {
        let base = EXE_BASE.load(Ordering::Relaxed);
        let app_win = *(base.wrapping_add(RVA_APP_WINDOW_GLOBAL) as *const *mut u8);
        if !app_win.is_null() {
            *(app_win.add(0x90) as *const f64)
        } else {
            1.0 / (fps as f64)
        }
    };

    let orig: FnAppUpdate = std::mem::transmute(TRAMP_APP_UPDATE.load(Ordering::SeqCst));
    orig(app, 0);

    // If the 60Hz tick fired (and vanilla zeroed [app + 0x2930]), restore exact fractional remainder
    // so non-60-multiple FPS caps (e.g. 144, 165, 500, 1000) have zero timer/animation drift!
    if fps != 60 && *(app.add(0x293C)) != 0 {
        const TICK_60: f64 = 1.0 / 60.0;
        let rem = (prev_acc + dt) - TICK_60;
        if rem > 0.0 && rem < TICK_60 {
            *(app.add(0x2930) as *mut f64) = rem;
        }
    }

    if let Some(fid) = sim_fid {
        reflex::set_marker(fid, MARKER_SIMULATION_END, cfg.reflex_mode);
    }
}

/// Hook on player input/rotation update (RVA 0x024B70, __thiscall):
/// Fixes vanilla cvttsd2si truncation asymmetry where turning left (+delta) lost the fractional part
/// (e.g. 100 + 2.25 -> 102 = +2 deg = 480 deg/s) while turning right (-delta) rounded away from zero
/// (e.g. 100 - 2.25 -> 97 = -3 deg = 720 deg/s — 50% faster than left!).
unsafe extern "fastcall" fn hooked_player_input(app: *mut u8, _edx: usize) {
    let orig: FnAppUpdate = std::mem::transmute(TRAMP_PLAYER_INPUT.load(Ordering::SeqCst));
    orig(app, 0);

    // Gameplay active check (matches 0x425084..0x4250A2: pause/death timer == 0.0 && gameState > -2)
    let timer = *(app.add(0x188) as *const f32);
    let state = *(app.add(0x54B4) as *const i32);
    if timer != 0.0 || state <= -2 {
        PLAYER_ANGLE_ACC = 0.0;
        LAST_TURN_DIR = 0;
        LAST_PLAYER_TARGET = -1;
        return;
    }

    let left_held = *(app.add(0x3B)) != 0;
    let right_held = *(app.add(0x3C)) != 0;
    let cur_angle = *(app.add(0x297C) as *const i32);

    // Only override when actively turning left or right (matches 0x4250A8..0x42514F priority: left first, then right)
    let dir: i32 = if left_held {
        1
    } else if right_held {
        -1
    } else {
        PLAYER_ANGLE_ACC = 0.0;
        LAST_TURN_DIR = 0;
        LAST_PLAYER_TARGET = *(app.add(0x2980) as *const i32);
        return;
    };

    // Reset fractional remainder if direction flipped or player angle was clamped by a wall / reset
    if dir != LAST_TURN_DIR || (LAST_PLAYER_TARGET >= 0 && cur_angle != LAST_PLAYER_TARGET) {
        PLAYER_ANGLE_ACC = 0.0;
    }

    let player_speed = *(app.add(0x2984) as *const i32) as f64;
    let speed_scale = *(app.add(0x2950) as *const f64);
    let exact_delta = (dir as f64) * player_speed * speed_scale;

    let total = PLAYER_ANGLE_ACC + exact_delta;
    // round() (half away from zero) is 100% symmetrical for +x and -x and keeps
    // instantaneous & short-tap error <= 0.5 deg (vs <= 1.0 deg for trunc()).
    let step = total.round() as i32;
    PLAYER_ANGLE_ACC = total - (step as f64);

    let new_target = (cur_angle + step).rem_euclid(360);
    *(app.add(0x2980) as *mut i32) = new_target;
    LAST_PLAYER_TARGET = new_target;
    LAST_TURN_DIR = dir;
}

unsafe fn query_drawable_size() -> (i32, i32) {
    if let Some((rw, rh)) = get_active_render_size() {
        if rw > 0 && rh > 0 {
            return (rw, rh);
        }
    }
    let win = SDL_WINDOW.load(Ordering::SeqCst) as *mut c_void;
    let get_ds = TRAMP_GET_DRAWABLE_SIZE.load(Ordering::SeqCst);
    if !win.is_null() && get_ds != 0 {
        let f: FnGetDrawableSize = std::mem::transmute(get_ds);
        let mut w = 0i32;
        let mut h = 0i32;
        f(win, &mut w, &mut h);
        if w > 0 && h > 0 {
            return (w, h);
        }
    }
    let cfg = get_config();
    (cfg.current_width.max(768), cfg.current_height.max(480))
}

/// Dynamically expands wall draw cull distance ([world + 0x00] = [app + 0x10], [world + 0x5470] = [app + 0x5480])
/// from vanilla 3500 (700 world units) so walls never pop in mid-screen on 21:9 (~4600) or 32:9 (~6800) ultrawides!
unsafe fn apply_ultrawide_wall_cull(app: usize, dw: i32, dh: i32, mode: WidescreenMode) {
    if app == 0 || dw <= 0 || dh <= 0 {
        return;
    }
    let app_ptr = app as *mut u8;
    let draw_dist: i32 = if mode == WidescreenMode::Vanilla {
        3500
    } else {
        let aspect = dw as f64 / dh as f64;
        if aspect > 1.6 {
            let half_w = 240.0 * aspect;
            let diag = (half_w * half_w + 240.0 * 240.0).sqrt();
            // Projection scale is ~0.7825; divide by 0.70 for 3D tilt margin, then * 5 for game's 5x wall units
            let needed = ((diag / 0.70) * 5.0).ceil() as i32;
            needed.max(3500).min(12000)
        } else {
            3500
        }
    };
    *(app_ptr.add(0x10) as *mut i32) = draw_dist;
    // Only overwrite active cull distance [world + 0x5470] if not in zoom-out animation (100000)
    let cur = *(app_ptr.add(0x5480) as *const i32);
    if cur < 50000 {
        *(app_ptr.add(0x5480) as *mut i32) = draw_dist;
    }
    if draw_dist > 3500 {
        log_line(&format!(
            "Ultrawide wall cull distance expanded: 3500 -> {} (aspect {:.3}, {}x{})",
            draw_dist,
            dw as f64 / dh as f64,
            dw,
            dh
        ));
    }
}

/// Hook on Graphics::init (RVA 0x01F9F0, __thiscall): computes native 16:9 / 21:9 / 32:9 Hor+ virtual width!
unsafe extern "fastcall" fn hooked_graphics_init(this: *mut u8, _edx: usize, app_sub: *mut u8) {
    let orig: FnGraphicsInit = std::mem::transmute(TRAMP_GRAPHICS_INIT.load(Ordering::SeqCst));
    orig(this, 0, app_sub);

    let app = (this as usize).saturating_sub(0x101B8);
    APP_PTR.store(app, Ordering::SeqCst);

    let cfg = get_config();
    apply_black_bar_patch(cfg.widescreen_mode != WidescreenMode::Vanilla);

    let (dw, dh) = query_drawable_size();
    apply_ultrawide_wall_cull(app, dw, dh, cfg.widescreen_mode);

    if cfg.widescreen_mode == WidescreenMode::NativeWide && dw > 0 && dh > 0 {
        let aspect = dw as f64 / dh as f64;
        let virt_w = if aspect > 1.6 {
            let raw = (480.0 * aspect).ceil() as i32;
            let even = (raw + 1) & !1;
            even.max(768)
        } else {
            768
        };
        let virt_h = 480i32;
        *(this.add(0x00) as *mut i32) = virt_w;
        *(this.add(0x04) as *mut i32) = virt_h;
        *(this.add(0x08) as *mut i32) = virt_w / 2;
        *(this.add(0x0C) as *mut i32) = virt_h / 2;
        *(this.add(0x10) as *mut i32) = virt_w;
        *(this.add(0x14) as *mut i32) = virt_h;
        log_line(&format!(
            "Graphics::init NativeWide: drawable={}x{} (aspect {:.3}) -> virtual={}x{} (mid={})",
            dw, dh, aspect, virt_w, virt_h, virt_w / 2
        ));
    }
}

/// Hook on Graphics::updateScreenScale (RVA 0x024610, __thiscall): fixes hardcoded 1.6 aspect comparison!
unsafe extern "fastcall" fn hooked_update_screen_scale(
    this: *mut u8,
    _edx: usize,
    app_sub: *mut u8,
    use_explicit: i32,
    exp_w: i32,
    exp_h: i32,
) {
    let orig: FnUpdateScale = std::mem::transmute(TRAMP_UPDATE_SCALE.load(Ordering::SeqCst));
    orig(this, 0, app_sub, use_explicit, exp_w, exp_h);

    let cfg = get_config();
    if cfg.widescreen_mode != WidescreenMode::NativeWide {
        return;
    }

    let win_w = *(this.add(0x18) as *const i32) as f64;
    let win_h = *(this.add(0x1C) as *const i32) as f64;
    let virt_w = *(app_sub.add(0x1E8) as *const i32) as f64;
    let virt_h = *(app_sub.add(0x1EC) as *const i32) as f64;
    if win_w <= 0.0 || win_h <= 0.0 || virt_w <= 0.0 || virt_h <= 0.0 {
        return;
    }

    let aspect = win_w / win_h;
    let (scale, off_x, off_y) = if aspect >= 1.6 {
        let s = win_h / virt_h;
        let ox = (win_w - virt_w * s) * 0.5;
        (s, ox, 0.0)
    } else {
        let s = win_w / virt_w;
        let oy = ((win_h - virt_h * s) * 0.5).max(0.0);
        (s, 0.0, oy)
    };

    *(this.add(0x20) as *mut f64) = scale;
    *(this.add(0x28) as *mut f64) = scale;
    *(this.add(0x30) as *mut f64) = off_x;
    *(this.add(0x38) as *mut f64) = off_y;
}

/// Hook on FNA3D_GetDrawableSize (RVA 0x04D2F0): reports custom render resolution in Borderless Fullscreen!
unsafe extern "C" fn hooked_fna3d_get_drawable_size(
    window: *mut c_void,
    w_out: *mut i32,
    h_out: *mut i32,
) {
    let orig: FnGetDrawableSize =
        std::mem::transmute(TRAMP_GET_DRAWABLE_SIZE.load(Ordering::SeqCst));
    orig(window, w_out, h_out);

    let cfg = get_config();
    if cfg.display_mode == DisplayMode::Borderless && cfg.width >= 320 && cfg.height >= 240 {
        if !w_out.is_null() {
            *w_out = cfg.width;
        }
        if !h_out.is_null() {
            *h_out = cfg.height;
        }
    }
}

unsafe fn trigger_game_resize_and_reset() {
    let base = EXE_BASE.load(Ordering::SeqCst);
    let app = APP_PTR.load(Ordering::SeqCst);
    let win = SDL_WINDOW.load(Ordering::SeqCst) as *mut c_void;
    if base == 0 || win.is_null() {
        return;
    }

    let mut w = 0i32;
    let mut h = 0i32;
    hooked_fna3d_get_drawable_size(win, &mut w, &mut h);
    if w <= 0 || h <= 0 {
        return;
    }

    let app_win = *(base.wrapping_add(RVA_APP_WINDOW_GLOBAL) as *const *mut u8);
    if !app_win.is_null() {
        let device = *(app_win.add(0x08) as *const *mut c_void);
        if !device.is_null() {
            *(app_win.add(0x0C) as *mut i32) = w;
            *(app_win.add(0x10) as *mut i32) = h;
            let reset_fn: FnResetBackbuffer =
                std::mem::transmute(base + RVA_FNA3D_RESET_BACKBUFFER);
            reset_fn(device, app_win.add(0x0C) as *mut c_void);
        }
    }

    if app != 0 {
        let wr: FnWindowResized = std::mem::transmute(base + RVA_WINDOW_RESIZED);
        wr(app as *mut u8, 0, w, h);
    }
}

pub unsafe fn apply_display_and_resolution_now() {
    let win = SDL_WINDOW.load(Ordering::SeqCst) as *mut c_void;
    if win.is_null() {
        return;
    }
    let cfg = get_config();
    let set_fs: FnSdlSetWindowFs = std::mem::transmute(ORIG_SDL_SET_WINDOW_FS.load(Ordering::SeqCst));
    let set_sz: FnSdlSetWindowSize =
        std::mem::transmute(ORIG_SDL_SET_WINDOW_SIZE.load(Ordering::SeqCst));
    let set_pos: FnSdlSetWindowPos =
        std::mem::transmute(ORIG_SDL_SET_WINDOW_POS.load(Ordering::SeqCst));

    match cfg.display_mode {
        DisplayMode::Borderless => {
            set_fs(win, SDL_WINDOW_FULLSCREEN_DESKTOP);
        }
        DisplayMode::Windowed => {
            set_fs(win, 0);
            let w = if cfg.width >= 320 { cfg.width } else { 1280 };
            let h = if cfg.height >= 240 { cfg.height } else { 720 };
            set_sz(win, w, h);
            set_pos(win, SDL_WINDOWPOS_CENTERED, SDL_WINDOWPOS_CENTERED);
        }
    }

    trigger_game_resize_and_reset();
}

pub unsafe fn refresh_widescreen_now() {
    let cfg = get_config();
    apply_black_bar_patch(cfg.widescreen_mode != WidescreenMode::Vanilla);
    let base = EXE_BASE.load(Ordering::SeqCst);
    let app = APP_PTR.load(Ordering::SeqCst);
    if base != 0 && app != 0 {
        let (w, h) = query_drawable_size();
        let wr: FnWindowResized = std::mem::transmute(base + RVA_WINDOW_RESIZED);
        wr(app as *mut u8, 0, w, h);
    }
}

unsafe extern "C" fn hooked_sdl_create_window(
    title: *const c_char,
    x: c_int,
    y: c_int,
    w: c_int,
    h: c_int,
    flags: u32,
) -> *mut c_void {
    let orig: FnSdlCreateWindow =
        std::mem::transmute(ORIG_SDL_CREATE_WINDOW.load(Ordering::SeqCst));

    let is_main = !title.is_null()
        && CStr::from_ptr(title)
            .to_str()
            .map(|s| s.contains("Super Hexagon"))
            .unwrap_or(false);

    if !is_main {
        return orig(title, x, y, w, h, flags);
    }

    let cfg = get_config();
    let mon_w = GetSystemMetrics(SM_CXSCREEN).max(1280);
    let mon_h = GetSystemMetrics(SM_CYSCREEN).max(720);

    let (nw, nh, mut nflags) = match cfg.display_mode {
        DisplayMode::Borderless => (
            mon_w,
            mon_h,
            flags | SDL_WINDOW_FULLSCREEN_DESKTOP | SDL_WINDOW_RESIZABLE,
        ),
        DisplayMode::Windowed => {
            let ww = if cfg.width >= 320 { cfg.width } else { 1280 };
            let wh = if cfg.height >= 240 { cfg.height } else { 720 };
            (ww, wh, (flags & !SDL_WINDOW_FULLSCREEN_DESKTOP) | SDL_WINDOW_RESIZABLE)
        }
    };
    nflags |= SDL_WINDOW_RESIZABLE;

    log_line(&format!(
        "SDL_CreateWindow intercepted: {}x{} -> {}x{}, flags=0x{:X} (mode={:?})",
        w, h, nw, nh, nflags, cfg.display_mode
    ));

    let win = orig(title, SDL_WINDOWPOS_CENTERED, SDL_WINDOWPOS_CENTERED, nw, nh, nflags);
    SDL_WINDOW.store(win as usize, Ordering::SeqCst);
    win
}

unsafe extern "C" fn hooked_sdl_set_window_position(win: *mut c_void, x: c_int, y: c_int) {
    let orig: FnSdlSetWindowPos =
        std::mem::transmute(ORIG_SDL_SET_WINDOW_POS.load(Ordering::SeqCst));
    let cfg = get_config();
    if win as usize == SDL_WINDOW.load(Ordering::SeqCst) {
        if cfg.display_mode == DisplayMode::Borderless {
            return;
        }
        orig(win, SDL_WINDOWPOS_CENTERED, SDL_WINDOWPOS_CENTERED);
        return;
    }
    orig(win, x, y);
}

unsafe extern "C" fn hooked_sdl_set_window_fullscreen(win: *mut c_void, flags: u32) -> c_int {
    let orig: FnSdlSetWindowFs =
        std::mem::transmute(ORIG_SDL_SET_WINDOW_FS.load(Ordering::SeqCst));
    if win as usize == SDL_WINDOW.load(Ordering::SeqCst) {
        if !STARTUP_APPLIED.swap(true, Ordering::SeqCst) {
            let cfg = get_config();
            let desired = match cfg.display_mode {
                DisplayMode::Borderless => SDL_WINDOW_FULLSCREEN_DESKTOP,
                DisplayMode::Windowed => 0,
            };
            log_line(&format!(
                "Startup SDL_SetWindowFullscreen: game asked 0x{:X}, applying INI 0x{:X}",
                flags, desired
            ));
            let res = orig(win, desired);
            if desired == 0 {
                let set_sz: FnSdlSetWindowSize =
                    std::mem::transmute(ORIG_SDL_SET_WINDOW_SIZE.load(Ordering::SeqCst));
                let set_pos: FnSdlSetWindowPos =
                    std::mem::transmute(ORIG_SDL_SET_WINDOW_POS.load(Ordering::SeqCst));
                let ww = if cfg.width >= 320 { cfg.width } else { 1280 };
                let wh = if cfg.height >= 240 { cfg.height } else { 720 };
                set_sz(win, ww, wh);
                set_pos(win, SDL_WINDOWPOS_CENTERED, SDL_WINDOWPOS_CENTERED);
                trigger_game_resize_and_reset();
            }
            return res;
        } else {
            let is_fs = (flags & SDL_WINDOW_FULLSCREEN_DESKTOP) != 0;
            update_config(|c| {
                c.display_mode = if is_fs {
                    DisplayMode::Borderless
                } else {
                    DisplayMode::Windowed
                };
            });
        }
    }
    orig(win, flags)
}

/// Hook on 2D menu/HUD slanted boxes renderer (RVA 0x005DD0):
/// Skips drawing background menu boxes (ESC-QUIT, START GAME, arrows, HUD boxes) while our
/// native Settings screen is open, leaving ONLY the classic rotating 3D hexagonal background!
unsafe extern "fastcall" fn hooked_draw_ui_boxes(
    world: *mut u8,
    _edx: usize,
    graphics: *mut u8,
    arg2: *mut u8,
) {
    if is_visible() {
        return;
    }
    let orig: FnDrawUi = std::mem::transmute(TRAMP_DRAW_UI_BOXES.load(Ordering::SeqCst));
    orig(world, 0, graphics, arg2);
}

/// Hook on 2D menu/HUD text renderer (RVA 0x007B50):
/// Skips drawing background text (SUPER HEXAGON, START GAME, ESC-QUIT, PRESS SPACE, TIME, BEST)
/// while our native Settings screen is open!
unsafe extern "fastcall" fn hooked_draw_ui_text(
    world: *mut u8,
    _edx: usize,
    graphics: *mut u8,
    arg2: *mut u8,
) {
    if is_visible() {
        return;
    }
    let orig: FnDrawUi = std::mem::transmute(TRAMP_DRAW_UI_TEXT.load(Ordering::SeqCst));
    orig(world, 0, graphics, arg2);
}

/// Intercept game's own SDL_ShowCursor calls so our focus/state-aware cursor manager owns visibility.
unsafe extern "C" fn hooked_sdl_show_cursor(toggle: c_int) -> c_int {
    let orig_ptr = ORIG_SDL_SHOW_CURSOR.load(Ordering::SeqCst);
    if orig_ptr == 0 {
        return 0;
    }
    let orig: FnSdlShowCursor = std::mem::transmute(orig_ptr);
    if toggle < 0 {
        // Query current state (-1)
        return orig(-1);
    }
    // Defer actual visibility to update_cursor_and_clip()
    if LAST_CURSOR_VISIBLE >= 0 {
        LAST_CURSOR_VISIBLE
    } else {
        orig(-1)
    }
}

unsafe fn set_cursor_visible(want: bool) {
    let want_i = if want { 1 } else { 0 };
    if LAST_CURSOR_VISIBLE == want_i {
        return;
    }
    let orig_ptr = ORIG_SDL_SHOW_CURSOR.load(Ordering::SeqCst);
    if orig_ptr != 0 {
        let orig: FnSdlShowCursor = std::mem::transmute(orig_ptr);
        orig(want_i);
        LAST_CURSOR_VISIBLE = want_i;
    }
}

unsafe fn release_cursor_clip() {
    if CURSOR_CLIPPED {
        let _ = ClipCursor(None);
        CURSOR_CLIPPED = false;
    }
}

/// Keyboard-only cursor manager & window ClipCursor confinement:
/// - Focused: confines mouse strictly inside game client rect and ALWAYS hides the cursor!
/// - Alt-Tab / Focus lost / Minimized: immediately releases ClipCursor and restores cursor visibility.
unsafe fn update_cursor_and_clip() {
    let hwnd = get_game_hwnd();
    if hwnd.0.is_null() {
        return;
    }

    let focused = GetForegroundWindow() == hwnd && !IsIconic(hwnd).as_bool();
    if !focused {
        release_cursor_clip();
        set_cursor_visible(true);
        return;
    }

    // Confine mouse inside game client area while focused
    let mut rc = RECT::default();
    if GetClientRect(hwnd, &mut rc).is_ok() && (rc.right - rc.left) > 0 && (rc.bottom - rc.top) > 0
    {
        let mut tl = POINT { x: rc.left, y: rc.top };
        let mut br = POINT { x: rc.right, y: rc.bottom };
        if ClientToScreen(hwnd, &mut tl).as_bool() && ClientToScreen(hwnd, &mut br).as_bool() {
            let clip = RECT {
                left: tl.x,
                top: tl.y,
                right: br.x,
                bottom: br.y,
            };
            if ClipCursor(Some(&clip)).is_ok() {
                CURSOR_CLIPPED = true;
            }
        }
    }

    // Keyboard-only mode: ALWAYS hide cursor while the game has focus!
    set_cursor_visible(false);
}

unsafe extern "C" fn hooked_sdl_poll_event(ev: *mut u8) -> c_int {
    let orig: FnSdlPollEvent = std::mem::transmute(ORIG_SDL_POLL_EVENT.load(Ordering::SeqCst));
    update_cursor_and_clip();
    loop {
        let ret = orig(ev);
        if ret == 0 || ev.is_null() {
            return ret;
        }
        let ev_type = *(ev as *const u32);
        if ev_type == SDL_WINDOWEVENT {
            // SDL_WindowEvent: event subtype byte is at offset 12
            let win_ev = *ev.add(12);
            if win_ev == SDL_WINDOWEVENT_FOCUS_LOST || win_ev == SDL_WINDOWEVENT_MINIMIZED {
                release_cursor_clip();
                set_cursor_visible(true);
            } else if win_ev == SDL_WINDOWEVENT_FOCUS_GAINED {
                update_cursor_and_clip();
            }
        } else if ev_type == SDL_MOUSEMOTION
            || ev_type == SDL_MOUSEBUTTONDOWN
            || ev_type == SDL_MOUSEBUTTONUP
            || ev_type == SDL_MOUSEWHEEL
        {
            // Mouse input completely disabled (keyboard-only!)
            continue;
        } else if ev_type == SDL_KEYDOWN {
            let kb = &*(ev as *const SdlKeyboardEvent);
            let (consumed, action) = handle_key(kb.scancode, kb.keymod);
            match action {
                OverlayAction::ApplyDisplayAndResolution => apply_display_and_resolution_now(),
                OverlayAction::RefreshWidescreen => refresh_widescreen_now(),
                OverlayAction::ApplyFpsCap => apply_target_fps_now(),
                OverlayAction::ApplyReflex => reflex::apply_mode(get_config().reflex_mode),
                OverlayAction::None => {}
            }
            if consumed {
                continue;
            }
        } else if (ev_type == SDL_KEYUP || ev_type == SDL_TEXTINPUT) && is_visible() {
            continue;
        }
        return ret;
    }
}

unsafe extern "C" fn hooked_sdl_load_function(
    handle: *mut c_void,
    name: *const c_char,
) -> *mut c_void {
    let orig: FnSdlLoadFunction =
        std::mem::transmute(ORIG_SDL_LOAD_FUNCTION.load(Ordering::SeqCst));
    let real_fn = orig(handle, name);
    if !name.is_null() && !real_fn.is_null() {
        if let Ok(s) = CStr::from_ptr(name).to_str() {
            if s == "CreateDXGIFactory1" {
                set_orig_create_dxgi_factory1(real_fn as usize);
                log_line(&format!(
                    "Intercepted SDL_LoadFunction(CreateDXGIFactory1) -> real=0x{:08X}",
                    real_fn as usize
                ));
                return hooked_create_dxgi_factory1 as *mut c_void;
            }
        }
    }
    real_fn
}

pub unsafe fn install_all_hooks() {
    let hmod: HMODULE = match GetModuleHandleA(PCSTR::null()) {
        Ok(h) => h,
        Err(_) => {
            log_line("GetModuleHandleA(NULL) failed!");
            return;
        }
    };
    let base = hmod.0 as usize;
    EXE_BASE.store(base, Ordering::SeqCst);
    log_line(&format!("SuperHexagon.exe ImageBase = 0x{:08X}", base));

    // 1. IAT hooks on SDL2.dll imports inside SuperHexagon.exe
    if let Some(o) = hook_iat(
        base,
        "SDL2.dll",
        "SDL_CreateWindow",
        hooked_sdl_create_window as *const () as usize,
    ) {
        ORIG_SDL_CREATE_WINDOW.store(o, Ordering::SeqCst);
    }
    if let Some(o) = hook_iat(
        base,
        "SDL2.dll",
        "SDL_SetWindowPosition",
        hooked_sdl_set_window_position as *const () as usize,
    ) {
        ORIG_SDL_SET_WINDOW_POS.store(o, Ordering::SeqCst);
    }
    if let Some(o) = hook_iat(
        base,
        "SDL2.dll",
        "SDL_SetWindowFullscreen",
        hooked_sdl_set_window_fullscreen as *const () as usize,
    ) {
        ORIG_SDL_SET_WINDOW_FS.store(o, Ordering::SeqCst);
    }
    if let Some(o) = hook_iat(
        base,
        "SDL2.dll",
        "SDL_PollEvent",
        hooked_sdl_poll_event as *const () as usize,
    ) {
        ORIG_SDL_POLL_EVENT.store(o, Ordering::SeqCst);
    }
    if let Some(o) = hook_iat(
        base,
        "SDL2.dll",
        "SDL_LoadFunction",
        hooked_sdl_load_function as *const () as usize,
    ) {
        ORIG_SDL_LOAD_FUNCTION.store(o, Ordering::SeqCst);
    }
    if let Some(o) = hook_iat(
        base,
        "SDL2.dll",
        "SDL_ShowCursor",
        hooked_sdl_show_cursor as *const () as usize,
    ) {
        ORIG_SDL_SHOW_CURSOR.store(o, Ordering::SeqCst);
    }
    if let Some(o) = hook_iat(base, "SDL2.dll", "SDL_SetWindowSize", 0) {
        let _ = hook_iat(base, "SDL2.dll", "SDL_SetWindowSize", o);
        ORIG_SDL_SET_WINDOW_SIZE.store(o, Ordering::SeqCst);
    }

    log_line(&format!(
        "IAT hooks installed: CreateWindow=0x{:X}, PollEvent=0x{:X}, LoadFunction=0x{:X}",
        ORIG_SDL_CREATE_WINDOW.load(Ordering::SeqCst),
        ORIG_SDL_POLL_EVENT.load(Ordering::SeqCst),
        ORIG_SDL_LOAD_FUNCTION.load(Ordering::SeqCst)
    ));

    // 2. Trampoline hooks on SuperHexagon.exe rendering, aspect, and timing functions
    if let Some(t) = install_trampoline(
        base + RVA_GRAPHICS_INIT,
        &[0x55, 0x8B, 0xEC, 0x56, 0x57, 0x8B, 0xF9],
        hooked_graphics_init as *const () as usize,
    ) {
        TRAMP_GRAPHICS_INIT.store(t, Ordering::SeqCst);
        log_line("Installed trampoline hook on Graphics::init");
    }

    if let Some(t) = install_trampoline(
        base + RVA_UPDATE_SCREEN_SCALE,
        &[0x55, 0x8B, 0xEC, 0x83, 0x7D, 0x0C, 0x00],
        hooked_update_screen_scale as *const () as usize,
    ) {
        TRAMP_UPDATE_SCALE.store(t, Ordering::SeqCst);
        log_line("Installed trampoline hook on Graphics::updateScreenScale");
    }

    if let Some(t) = install_trampoline(
        base + RVA_APP_UPDATE,
        &[0x55, 0x8B, 0xEC, 0x83, 0xEC, 0x08],
        hooked_app_update as *const () as usize,
    ) {
        TRAMP_APP_UPDATE.store(t, Ordering::SeqCst);
        log_line("Installed trampoline hook on app->update (240+ FPS timing)");
    }

    if let Some(t) = install_trampoline(
        base + RVA_PLAYER_INPUT,
        &[0x55, 0x8B, 0xEC, 0x6A, 0xFF],
        hooked_player_input as *const () as usize,
    ) {
        TRAMP_PLAYER_INPUT.store(t, Ordering::SeqCst);
        log_line("Installed trampoline hook on player input (symmetrical left/right high-FPS rotation)");
    }

    if let Some(t) = install_trampoline(
        base + RVA_DRAW_UI_BOXES,
        &[0x55, 0x8B, 0xEC, 0x6A, 0xFF],
        hooked_draw_ui_boxes as *const () as usize,
    ) {
        TRAMP_DRAW_UI_BOXES.store(t, Ordering::SeqCst);
        log_line("Installed trampoline hook on 2D UI boxes (clean background in Settings)");
    }

    if let Some(t) = install_trampoline(
        base + RVA_DRAW_UI_TEXT,
        &[0x55, 0x8B, 0xEC, 0x6A, 0xFF],
        hooked_draw_ui_text as *const () as usize,
    ) {
        TRAMP_DRAW_UI_TEXT.store(t, Ordering::SeqCst);
        log_line("Installed trampoline hook on 2D UI text (clean background in Settings)");
    }

    let ds_addr = base + RVA_FNA3D_GET_DRAWABLE_SIZE;
    let ds_bytes = std::slice::from_raw_parts(ds_addr as *const u8, 8);
    if ds_bytes[0] == 0x55 && ds_bytes[1] == 0x8B && ds_bytes[2] == 0xEC && ds_bytes[3] == 0xA1 {
        if let Some(t) = install_trampoline(
            ds_addr,
            ds_bytes,
            hooked_fna3d_get_drawable_size as *const () as usize,
        ) {
            TRAMP_GET_DRAWABLE_SIZE.store(t, Ordering::SeqCst);
            log_line("Installed trampoline hook on FNA3D_GetDrawableSize (8 bytes)");
        }
    }

    // 3. Patch round_to_tenth for exact delta-time scaling above 60 FPS
    patch_deltatime_precision(base);

    // 4. Patch initial window size pushed in main() (RVA 0x02DE88: push 480; push 768)
    let cfg = get_config();
    let main_push_addr = base + RVA_MAIN_PUSH_SIZE;
    let main_bytes = std::slice::from_raw_parts(main_push_addr as *const u8, 10);
    if main_bytes == [0x68, 0xE0, 0x01, 0x00, 0x00, 0x68, 0x00, 0x03, 0x00, 0x00] {
        let (init_w, init_h) = match cfg.display_mode {
            DisplayMode::Borderless => (
                GetSystemMetrics(SM_CXSCREEN).max(1280),
                GetSystemMetrics(SM_CYSCREEN).max(720),
            ),
            DisplayMode::Windowed => (
                if cfg.width >= 320 { cfg.width } else { 1280 },
                if cfg.height >= 240 { cfg.height } else { 720 },
            ),
        };
        let mut old_prot = PAGE_PROTECTION_FLAGS(0);
        if VirtualProtect(
            main_push_addr as *const c_void,
            10,
            PAGE_EXECUTE_READWRITE,
            &mut old_prot,
        )
        .is_ok()
        {
            ptr::copy_nonoverlapping(
                init_h.to_le_bytes().as_ptr(),
                (main_push_addr + 1) as *mut u8,
                4,
            );
            ptr::copy_nonoverlapping(
                init_w.to_le_bytes().as_ptr(),
                (main_push_addr + 6) as *mut u8,
                4,
            );
            let _ = VirtualProtect(main_push_addr as *const c_void, 10, old_prot, &mut old_prot);
            log_line(&format!(
                "Patched main() initial window size: 768x480 -> {}x{}",
                init_w, init_h
            ));
        }
    }

    // 5. Initial black-bar removal based on config
    apply_black_bar_patch(cfg.widescreen_mode != WidescreenMode::Vanilla);
}

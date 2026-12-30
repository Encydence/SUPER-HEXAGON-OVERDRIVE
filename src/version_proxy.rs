use std::ffi::c_void;
use std::sync::OnceLock;
use windows::core::{PCSTR, PCWSTR};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;

static REAL_VERSION: OnceLock<usize> = OnceLock::new();

fn real_module() -> HMODULE {
    let raw = *REAL_VERSION.get_or_init(|| unsafe {
        let mut buf = [0u16; 260];
        let len = GetSystemDirectoryW(Some(&mut buf)) as usize;
        let suffix: Vec<u16> = "\\version.dll\0".encode_utf16().collect();
        let mut path = Vec::with_capacity(len + suffix.len());
        path.extend_from_slice(&buf[..len]);
        path.extend_from_slice(&suffix);
        match LoadLibraryW(PCWSTR(path.as_ptr())) {
            Ok(h) => h.0 as usize,
            Err(_) => 0,
        }
    });
    HMODULE(raw as *mut c_void)
}

unsafe fn get_fn(name: &[u8]) -> Option<*const c_void> {
    let h = real_module();
    if h.0.is_null() {
        return None;
    }
    GetProcAddress(h, PCSTR(name.as_ptr())).map(|f| f as *const c_void)
}

#[no_mangle]
pub unsafe extern "system" fn proxy_GetFileVersionInfoA(
    a: *const u8,
    b: u32,
    c: u32,
    d: *mut c_void,
) -> i32 {
    if let Some(p) = get_fn(b"GetFileVersionInfoA\0") {
        let f: extern "system" fn(*const u8, u32, u32, *mut c_void) -> i32 = std::mem::transmute(p);
        return f(a, b, c, d);
    }
    0
}

#[no_mangle]
pub unsafe extern "system" fn proxy_GetFileVersionInfoByHandle(
    a: u32,
    b: *mut c_void,
    c: *mut *mut c_void,
    d: *mut u32,
) -> i32 {
    if let Some(p) = get_fn(b"GetFileVersionInfoByHandle\0") {
        let f: extern "system" fn(u32, *mut c_void, *mut *mut c_void, *mut u32) -> i32 =
            std::mem::transmute(p);
        return f(a, b, c, d);
    }
    0
}

#[no_mangle]
pub unsafe extern "system" fn proxy_GetFileVersionInfoExA(
    a: u32,
    b: *const u8,
    c: u32,
    d: u32,
    e: *mut c_void,
) -> i32 {
    if let Some(p) = get_fn(b"GetFileVersionInfoExA\0") {
        let f: extern "system" fn(u32, *const u8, u32, u32, *mut c_void) -> i32 =
            std::mem::transmute(p);
        return f(a, b, c, d, e);
    }
    0
}

#[no_mangle]
pub unsafe extern "system" fn proxy_GetFileVersionInfoExW(
    a: u32,
    b: *const u16,
    c: u32,
    d: u32,
    e: *mut c_void,
) -> i32 {
    if let Some(p) = get_fn(b"GetFileVersionInfoExW\0") {
        let f: extern "system" fn(u32, *const u16, u32, u32, *mut c_void) -> i32 =
            std::mem::transmute(p);
        return f(a, b, c, d, e);
    }
    0
}

#[no_mangle]
pub unsafe extern "system" fn proxy_GetFileVersionInfoSizeA(
    a: *const u8,
    b: *mut u32,
) -> u32 {
    if let Some(p) = get_fn(b"GetFileVersionInfoSizeA\0") {
        let f: extern "system" fn(*const u8, *mut u32) -> u32 = std::mem::transmute(p);
        return f(a, b);
    }
    0
}

#[no_mangle]
pub unsafe extern "system" fn proxy_GetFileVersionInfoSizeExA(
    a: u32,
    b: *const u8,
    c: *mut u32,
) -> u32 {
    if let Some(p) = get_fn(b"GetFileVersionInfoSizeExA\0") {
        let f: extern "system" fn(u32, *const u8, *mut u32) -> u32 = std::mem::transmute(p);
        return f(a, b, c);
    }
    0
}

#[no_mangle]
pub unsafe extern "system" fn proxy_GetFileVersionInfoSizeExW(
    a: u32,
    b: *const u16,
    c: *mut u32,
) -> u32 {
    if let Some(p) = get_fn(b"GetFileVersionInfoSizeExW\0") {
        let f: extern "system" fn(u32, *const u16, *mut u32) -> u32 = std::mem::transmute(p);
        return f(a, b, c);
    }
    0
}

#[no_mangle]
pub unsafe extern "system" fn proxy_GetFileVersionInfoSizeW(
    a: *const u16,
    b: *mut u32,
) -> u32 {
    if let Some(p) = get_fn(b"GetFileVersionInfoSizeW\0") {
        let f: extern "system" fn(*const u16, *mut u32) -> u32 = std::mem::transmute(p);
        return f(a, b);
    }
    0
}

#[no_mangle]
pub unsafe extern "system" fn proxy_GetFileVersionInfoW(
    a: *const u16,
    b: u32,
    c: u32,
    d: *mut c_void,
) -> i32 {
    if let Some(p) = get_fn(b"GetFileVersionInfoW\0") {
        let f: extern "system" fn(*const u16, u32, u32, *mut c_void) -> i32 =
            std::mem::transmute(p);
        return f(a, b, c, d);
    }
    0
}

#[no_mangle]
pub unsafe extern "system" fn proxy_VerFindFileA(
    a: u32,
    b: *const u8,
    c: *const u8,
    d: *const u8,
    e: *mut u8,
    f_: *mut u32,
    g: *mut u8,
    h: *mut u32,
) -> u32 {
    if let Some(p) = get_fn(b"VerFindFileA\0") {
        let f: extern "system" fn(u32, *const u8, *const u8, *const u8, *mut u8, *mut u32, *mut u8, *mut u32) -> u32 =
            std::mem::transmute(p);
        return f(a, b, c, d, e, f_, g, h);
    }
    0
}

#[no_mangle]
pub unsafe extern "system" fn proxy_VerFindFileW(
    a: u32,
    b: *const u16,
    c: *const u16,
    d: *const u16,
    e: *mut u16,
    f_: *mut u32,
    g: *mut u16,
    h: *mut u32,
) -> u32 {
    if let Some(p) = get_fn(b"VerFindFileW\0") {
        let f: extern "system" fn(u32, *const u16, *const u16, *const u16, *mut u16, *mut u32, *mut u16, *mut u32) -> u32 =
            std::mem::transmute(p);
        return f(a, b, c, d, e, f_, g, h);
    }
    0
}

#[no_mangle]
pub unsafe extern "system" fn proxy_VerInstallFileA(
    a: u32,
    b: *const u8,
    c: *const u8,
    d: *const u8,
    e: *const u8,
    f_: *const u8,
    g: *mut u8,
    h: *mut u32,
) -> u32 {
    if let Some(p) = get_fn(b"VerInstallFileA\0") {
        let f: extern "system" fn(u32, *const u8, *const u8, *const u8, *const u8, *const u8, *mut u8, *mut u32) -> u32 =
            std::mem::transmute(p);
        return f(a, b, c, d, e, f_, g, h);
    }
    0
}

#[no_mangle]
pub unsafe extern "system" fn proxy_VerInstallFileW(
    a: u32,
    b: *const u16,
    c: *const u16,
    d: *const u16,
    e: *const u16,
    f_: *const u16,
    g: *mut u16,
    h: *mut u32,
) -> u32 {
    if let Some(p) = get_fn(b"VerInstallFileW\0") {
        let f: extern "system" fn(u32, *const u16, *const u16, *const u16, *const u16, *const u16, *mut u16, *mut u32) -> u32 =
            std::mem::transmute(p);
        return f(a, b, c, d, e, f_, g, h);
    }
    0
}

#[no_mangle]
pub unsafe extern "system" fn proxy_VerLanguageNameA(a: u32, b: *mut u8, c: u32) -> u32 {
    if let Some(p) = get_fn(b"VerLanguageNameA\0") {
        let f: extern "system" fn(u32, *mut u8, u32) -> u32 = std::mem::transmute(p);
        return f(a, b, c);
    }
    0
}

#[no_mangle]
pub unsafe extern "system" fn proxy_VerLanguageNameW(a: u32, b: *mut u16, c: u32) -> u32 {
    if let Some(p) = get_fn(b"VerLanguageNameW\0") {
        let f: extern "system" fn(u32, *mut u16, u32) -> u32 = std::mem::transmute(p);
        return f(a, b, c);
    }
    0
}

#[no_mangle]
pub unsafe extern "system" fn proxy_VerQueryValueA(
    a: *const c_void,
    b: *const u8,
    c: *mut *mut c_void,
    d: *mut u32,
) -> i32 {
    if let Some(p) = get_fn(b"VerQueryValueA\0") {
        let f: extern "system" fn(*const c_void, *const u8, *mut *mut c_void, *mut u32) -> i32 =
            std::mem::transmute(p);
        return f(a, b, c, d);
    }
    0
}

#[no_mangle]
pub unsafe extern "system" fn proxy_VerQueryValueW(
    a: *const c_void,
    b: *const u16,
    c: *mut *mut c_void,
    d: *mut u32,
) -> i32 {
    if let Some(p) = get_fn(b"VerQueryValueW\0") {
        let f: extern "system" fn(*const c_void, *const u16, *mut *mut c_void, *mut u32) -> i32 =
            std::mem::transmute(p);
        return f(a, b, c, d);
    }
    0
}

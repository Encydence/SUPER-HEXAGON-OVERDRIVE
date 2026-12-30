use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayMode {
    Windowed = 0,
    Borderless = 1,
}

impl DisplayMode {
    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => DisplayMode::Borderless,
            _ => DisplayMode::Windowed,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            DisplayMode::Windowed => "WINDOWED",
            DisplayMode::Borderless => "BORDERLESS FULLSCREEN",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WidescreenMode {
    Vanilla = 0,
    NativeWide = 1,
    CenteredHud = 2,
}

impl WidescreenMode {
    pub fn from_i32(v: i32) -> Self {
        match v {
            0 => WidescreenMode::Vanilla,
            2 => WidescreenMode::CenteredHud,
            _ => WidescreenMode::NativeWide,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            WidescreenMode::Vanilla => "VANILLA 16:10 (BARS)",
            WidescreenMode::NativeWide => "NATIVE WIDE (EDGE HUD)",
            WidescreenMode::CenteredHud => "ULTRAWIDE (CENTER HUD)",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReflexMode {
    Off = 0,
    On = 1,
    OnBoost = 2,
}

impl ReflexMode {
    pub fn from_i32(v: i32) -> Self {
        match v {
            0 => ReflexMode::Off,
            2 => ReflexMode::OnBoost,
            _ => ReflexMode::On,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            ReflexMode::Off => "OFF",
            ReflexMode::On => "ON",
            ReflexMode::OnBoost => "ON + BOOST",
        }
    }
}

pub const FPS_PRESETS: &[i32] = &[60, 120, 144, 165, 180, 240, 300, 360, 480, 500, 1000];

#[derive(Clone, Debug)]
pub struct ModConfig {
    // Display & Resolution
    pub display_mode: DisplayMode,
    /// Window / render width. 0 = auto (native monitor width in borderless, 1280 in windowed).
    pub width: i32,
    /// Window / render height. 0 = auto (native monitor height in borderless, 720 in windowed).
    pub height: i32,
    pub widescreen_mode: WidescreenMode,

    // Frame Rate & Latency
    /// Target FPS cap (default 240; engine-safe with exact vanilla 60 FPS game speed).
    pub target_fps: i32,
    pub show_fps_counter: bool,
    /// NVIDIA Reflex Low Latency mode (OFF / ON / ON + BOOST), with DXGI MaxFrameLatency=1 fallback.
    pub reflex_mode: ReflexMode,

    // HDR10 PQ (R10G10B10A2 + BT.2020 + ST.2084)
    pub hdr_enabled: bool,
    pub force_hdr: bool,
    /// 0 = auto-detect from monitor HDR EDID (fallback 800 nits)
    pub hdr_peak_nits: f32,
    pub hdr_paper_white_nits: f32,
    pub hdr_highlight_boost: f32,
    pub hdr_saturation: f32,
    pub hdr_gamma: f32,
    pub hdr_glow: f32,
    pub hdr_black_floor: f32,

    // Runtime diagnostics (not persisted)
    pub windows_hdr_active: bool,
    pub detected_max_nits: f32,
    pub active_swapchain_hdr: bool,
    pub reflex_nvapi_supported: bool,
    pub current_width: i32,
    pub current_height: i32,
    pub measured_fps: f32,
}

impl Default for ModConfig {
    fn default() -> Self {
        Self {
            display_mode: DisplayMode::Borderless,
            width: 0,
            height: 0,
            widescreen_mode: WidescreenMode::NativeWide,
            target_fps: 240,
            show_fps_counter: false,
            reflex_mode: ReflexMode::On,
            hdr_enabled: true,
            force_hdr: false,
            hdr_peak_nits: 0.0,
            hdr_paper_white_nits: 220.0,
            hdr_highlight_boost: 1.0,
            hdr_saturation: 1.15,
            hdr_gamma: 1.05,
            hdr_glow: 0.0,
            hdr_black_floor: 0.0,
            windows_hdr_active: false,
            detected_max_nits: 0.0,
            active_swapchain_hdr: false,
            reflex_nvapi_supported: false,
            current_width: 1280,
            current_height: 720,
            measured_fps: 0.0,
        }
    }
}

pub static CONFIG: Mutex<Option<ModConfig>> = Mutex::new(None);

pub const RESOLUTION_PRESETS: &[(i32, i32, &str)] = &[
    (0, 0, "AUTO (NATIVE)"),
    (1280, 720, "1280X720 (16:9)"),
    (1600, 900, "1600X900 (16:9)"),
    (1920, 1080, "1920X1080 (16:9 FHD)"),
    (2560, 1440, "2560X1440 (16:9 QHD)"),
    (3840, 2160, "3840X2160 (16:9 4K)"),
    (2560, 1080, "2560X1080 (21:9)"),
    (3440, 1440, "3440X1440 (21:9 UWQHD)"),
    (3840, 1600, "3840X1600 (21:9 UWQHD+)"),
    (5120, 2160, "5120X2160 (21:9 5K2K)"),
    (3840, 1080, "3840X1080 (32:9 DFHD)"),
    (5120, 1440, "5120X1440 (32:9 DQHD)"),
    (7680, 2160, "7680X2160 (32:9 DUHD)"),
    (1920, 1200, "1920X1200 (16:10)"),
];

pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn ini_path() -> PathBuf {
    exe_dir().join("SuperHexagonOverdrive.ini")
}

pub fn legacy_ini_path() -> PathBuf {
    exe_dir().join("SuperHexagonHDR.ini")
}

pub fn log_path() -> PathBuf {
    exe_dir().join("SuperHexagonOverdrive.log")
}

pub fn log_line(msg: &str) {
    use std::io::Write;
    if let Ok(mut f) = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path())
    {
        let _ = writeln!(f, "[OVERDRIVE] {}", msg);
    }
}

pub fn init_config() -> ModConfig {
    let path = ini_path();
    let legacy = legacy_ini_path();
    let mut cfg = ModConfig::default();

    let read_path = if path.exists() {
        Some(path.clone())
    } else if legacy.exists() {
        Some(legacy)
    } else {
        None
    };

    if let Some(p) = read_path {
        if let Ok(content) = fs::read_to_string(&p) {
            for raw_line in content.lines() {
                let line = raw_line.trim();
                if line.is_empty()
                    || line.starts_with('#')
                    || line.starts_with(';')
                    || line.starts_with('[')
                {
                    continue;
                }
                if let Some((k, v)) = line.split_once('=') {
                    let key = k.trim();
                    let val = v.trim();
                    match key {
                        "DisplayMode" => {
                            if let Ok(n) = val.parse::<i32>() {
                                cfg.display_mode = DisplayMode::from_i32(n);
                            }
                        }
                        "Width" => {
                            if let Ok(n) = val.parse::<i32>() {
                                cfg.width = n.clamp(0, 15360);
                            }
                        }
                        "Height" => {
                            if let Ok(n) = val.parse::<i32>() {
                                cfg.height = n.clamp(0, 8640);
                            }
                        }
                        "WidescreenMode" => {
                            if let Ok(n) = val.parse::<i32>() {
                                cfg.widescreen_mode = WidescreenMode::from_i32(n);
                            }
                        }
                        "TargetFPS" => {
                            if let Ok(n) = val.parse::<i32>() {
                                cfg.target_fps = n.clamp(60, 1000);
                            }
                        }
                        "ShowFPSCounter" => {
                            cfg.show_fps_counter = val == "1" || val.eq_ignore_ascii_case("true");
                        }
                        "NvidiaReflex" => {
                            if let Ok(n) = val.parse::<i32>() {
                                cfg.reflex_mode = ReflexMode::from_i32(n);
                            }
                        }
                        "HDREnabled" => {
                            cfg.hdr_enabled = val == "1" || val.eq_ignore_ascii_case("true");
                        }
                        "ForceHDR" => {
                            cfg.force_hdr = val == "1" || val.eq_ignore_ascii_case("true");
                        }
                        "HDRPeakNits" => {
                            if let Ok(f) = val.parse::<f32>() {
                                cfg.hdr_peak_nits =
                                    if f <= 0.0 { 0.0 } else { f.clamp(200.0, 4000.0) };
                            }
                        }
                        "HDRPaperWhiteNits" => {
                            if let Ok(f) = val.parse::<f32>() {
                                cfg.hdr_paper_white_nits = f.clamp(80.0, 1000.0);
                            }
                        }
                        "HDRHighlightBoost" => {
                            if let Ok(f) = val.parse::<f32>() {
                                cfg.hdr_highlight_boost = f.clamp(0.0, 2.5);
                            }
                        }
                        "HDRSaturation" => {
                            if let Ok(f) = val.parse::<f32>() {
                                cfg.hdr_saturation = f.clamp(0.5, 2.0);
                            }
                        }
                        "HDRGamma" => {
                            if let Ok(f) = val.parse::<f32>() {
                                cfg.hdr_gamma = f.clamp(0.5, 2.0);
                            }
                        }
                        "HDRGlow" => {
                            if let Ok(f) = val.parse::<f32>() {
                                cfg.hdr_glow = f.clamp(0.0, 1.5);
                            }
                        }
                        "HDRBlackFloor" => {
                            if let Ok(f) = val.parse::<f32>() {
                                cfg.hdr_black_floor = f.clamp(-0.05, 0.05);
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        if !path.exists() {
            let _ = save_config(&cfg);
        }
    } else {
        let _ = save_config(&cfg);
    }

    if let Ok(mut guard) = CONFIG.lock() {
        *guard = Some(cfg.clone());
    }
    cfg
}

pub fn get_config() -> ModConfig {
    if let Ok(guard) = CONFIG.lock() {
        if let Some(c) = guard.as_ref() {
            return c.clone();
        }
    }
    ModConfig::default()
}

pub fn update_config<F: FnOnce(&mut ModConfig)>(f: F) -> ModConfig {
    if let Ok(mut guard) = CONFIG.lock() {
        let cfg = guard.get_or_insert_with(ModConfig::default);
        f(cfg);
        return cfg.clone();
    }
    ModConfig::default()
}

pub fn save_config(cfg: &ModConfig) -> std::io::Result<()> {
    let text = format!(
        "; SUPER-HEXAGON-OVERDRIVE — Native 16:9/21:9/32:9, 4K HiDPI, 240+ FPS, NVIDIA Reflex & HDR10 PQ\n\
         ; Press F1 or Insert in-game to open the native Settings screen!\n\
         ; Controls in Settings: Arrows = Adjust, Space/Enter = Save, Esc = Close\n\
         ; Hotkeys: F1/Insert = Settings, F2 = Toggle HDR10, F3 = Cycle Aspect Mode, Alt+Enter = Fullscreen\n\
         \n\
         [Display]\n\
         ; 0 = Windowed, 1 = Borderless Fullscreen\n\
         DisplayMode={}\n\
         ; Custom resolution width/height (0 = Auto: native monitor in Borderless, 1280x720 in Windowed)\n\
         ; Supports 16:9 (1920x1080, 2560x1440, 3840x2160), 21:9 (2560x1080, 3440x1440, 5120x2160), 32:9 (3840x1080, 5120x1440, 7680x2160)\n\
         Width={}\n\
         Height={}\n\
         ; 0 = Vanilla 16:10 (black bars), 1 = Native Wide Hor+ (Edge HUD), 2 = Ultrawide Hor+ (Centered 16:10 HUD)\n\
         WidescreenMode={}\n\
         \n\
         [Performance]\n\
         ; Target FPS cap (60 - 1000, default 240; exact vanilla 60 FPS gameplay speed & symmetrical turning)\n\
         ; Disable VSync in Super Hexagon's Options menu if FPS is capped to monitor refresh rate\n\
         TargetFPS={}\n\
         ; 1 = Show compact native FPS counter in bottom-right corner, 0 = Hidden\n\
         ShowFPSCounter={}\n\
         ; NVIDIA Reflex Low Latency: 0 = OFF, 1 = ON, 2 = ON + BOOST (DXGI MaxFrameLatency=1 fallback on AMD/Intel)\n\
         NvidiaReflex={}\n\
         \n\
         [HDR10]\n\
         ; 1 = Enable native HDR10 PQ (R10G10B10A2 + BT.2020 + ST.2084) when Windows HDR is active\n\
         HDREnabled={}\n\
         ; 1 = Force HDR10 PQ swapchain even if Windows HDR detection reports SDR\n\
         ForceHDR={}\n\
         ; Peak highlight brightness in nits (0 = Auto from monitor HDR EDID, or 200 - 4000)\n\
         HDRPeakNits={:.0}\n\
         ; Standard paper white brightness in nits (80 - 1000)\n\
         HDRPaperWhiteNits={:.0}\n\
         ; Highlight expansion strength (0.0 - 2.5)\n\
         HDRHighlightBoost={:.2}\n\
         ; Wide Color Gamut saturation multiplier (0.5 - 2.0)\n\
         HDRSaturation={:.2}\n\
         ; Contrast / Gamma curve (0.5 - 2.0)\n\
         HDRGamma={:.2}\n\
         ; Subtle chroma-selective HDR neon glow (0.0 - 1.5; 0.00 keeps edges razor-sharp)\n\
         HDRGlow={:.2}\n\
         ; Black level micro-adjustment (-0.05 to 0.05)\n\
         HDRBlackFloor={:.3}\n",
        cfg.display_mode as i32,
        cfg.width,
        cfg.height,
        cfg.widescreen_mode as i32,
        cfg.target_fps,
        if cfg.show_fps_counter { 1 } else { 0 },
        cfg.reflex_mode as i32,
        if cfg.hdr_enabled { 1 } else { 0 },
        if cfg.force_hdr { 1 } else { 0 },
        cfg.hdr_peak_nits,
        cfg.hdr_paper_white_nits,
        cfg.hdr_highlight_boost,
        cfg.hdr_saturation,
        cfg.hdr_gamma,
        cfg.hdr_glow,
        cfg.hdr_black_floor,
    );
    fs::write(ini_path(), text)
}

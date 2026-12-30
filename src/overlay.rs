use std::sync::Mutex;
use std::time::Instant;

use crate::config::{
    get_config, save_config, update_config, DisplayMode, ModConfig, ReflexMode, WidescreenMode,
    FPS_PRESETS, RESOLUTION_PRESETS,
};
use crate::ttf_font::{get_font_atlas, glyph_for, measure_text};

pub const MENU_ITEM_COUNT: usize = 16;

// Super Hexagon's signature 60-degree / 30-degree hexagonal angle: tan(30 deg) = 0.57735027
const TAN30: f32 = 0.57735027;

#[derive(Clone, Copy, Debug)]
pub enum OverlayAction {
    None,
    ApplyDisplayAndResolution,
    RefreshWidescreen,
    ApplyFpsCap,
    ApplyReflex,
}

pub struct OverlayState {
    pub visible: bool,
    pub selected: usize,
    pub preset_idx: usize,
    pub edit_width: i32,
    pub edit_height: i32,
    pub edit_display_mode: DisplayMode,
    pub toast_text: String,
    pub toast_until: Option<Instant>,
}

impl Default for OverlayState {
    fn default() -> Self {
        Self {
            visible: false,
            selected: 0,
            preset_idx: 0,
            edit_width: 0,
            edit_height: 0,
            edit_display_mode: DisplayMode::Borderless,
            toast_text: String::new(),
            toast_until: None,
        }
    }
}

pub static OVERLAY: Mutex<Option<OverlayState>> = Mutex::new(None);

fn with_overlay<R, F: FnOnce(&mut OverlayState) -> R>(f: F) -> R {
    let mut guard = OVERLAY.lock().unwrap();
    let state = guard.get_or_insert_with(OverlayState::default);
    f(state)
}

pub fn show_toast(msg: &str, secs: u64) {
    with_overlay(|st| {
        st.toast_text = msg.to_string();
        st.toast_until = Some(Instant::now() + std::time::Duration::from_secs(secs));
    });
}

pub fn is_visible() -> bool {
    with_overlay(|st| st.visible)
}

pub fn toggle_visible() {
    let cfg = get_config();
    with_overlay(|st| {
        st.visible = !st.visible;
        if st.visible {
            st.edit_width = cfg.width;
            st.edit_height = cfg.height;
            st.edit_display_mode = cfg.display_mode;
            st.preset_idx = RESOLUTION_PRESETS
                .iter()
                .position(|&(w, h, _)| w == cfg.width && h == cfg.height)
                .unwrap_or(0);
        }
    });
}

// SDL2 scancodes
pub const SDL_SCANCODE_RETURN: i32 = 40;
pub const SDL_SCANCODE_ESCAPE: i32 = 41;
pub const SDL_SCANCODE_SPACE: i32 = 44;
pub const SDL_SCANCODE_F1: i32 = 58;
pub const SDL_SCANCODE_F2: i32 = 59;
pub const SDL_SCANCODE_F3: i32 = 60;
pub const SDL_SCANCODE_INSERT: i32 = 73;
pub const SDL_SCANCODE_RIGHT: i32 = 79;
pub const SDL_SCANCODE_LEFT: i32 = 80;
pub const SDL_SCANCODE_DOWN: i32 = 81;
pub const SDL_SCANCODE_UP: i32 = 82;
pub const SDL_SCANCODE_KP_ENTER: i32 = 88;
pub const SDL_SCANCODE_W: i32 = 26;
pub const SDL_SCANCODE_S: i32 = 22;
pub const SDL_SCANCODE_A: i32 = 4;
pub const SDL_SCANCODE_D: i32 = 7;

fn step_fps_preset(cur: i32, dir: i32) -> i32 {
    let n = FPS_PRESETS.len() as i32;
    if let Some(pos) = FPS_PRESETS.iter().position(|&f| f == cur) {
        return FPS_PRESETS[((pos as i32 + dir + n) % n) as usize];
    }
    if dir > 0 {
        FPS_PRESETS
            .iter()
            .copied()
            .find(|&f| f > cur)
            .unwrap_or(FPS_PRESETS[0])
    } else {
        FPS_PRESETS
            .iter()
            .rev()
            .copied()
            .find(|&f| f < cur)
            .unwrap_or(*FPS_PRESETS.last().unwrap())
    }
}

/// Adjust settings exclusively via Left/Right arrows (or A/D).
fn adjust_item(st: &mut OverlayState, idx: usize, dir: i32, shift: bool, ctrl: bool) -> OverlayAction {
    let mut action = OverlayAction::None;
    let step_px = if ctrl {
        1
    } else if shift {
        100
    } else {
        10
    };
    match idx {
        0 => {
            st.edit_display_mode = match st.edit_display_mode {
                DisplayMode::Windowed => DisplayMode::Borderless,
                DisplayMode::Borderless => DisplayMode::Windowed,
            };
        }
        1 => {
            let n = RESOLUTION_PRESETS.len() as i32;
            st.preset_idx = ((st.preset_idx as i32 + dir + n) % n) as usize;
            let (pw, ph, _) = RESOLUTION_PRESETS[st.preset_idx];
            st.edit_width = pw;
            st.edit_height = ph;
        }
        2 => {
            if st.edit_width == 0 && dir > 0 {
                st.edit_width = 1280;
                if st.edit_height == 0 {
                    st.edit_height = 720;
                }
            } else {
                let nw = st.edit_width + dir * step_px;
                st.edit_width = if nw < 320 { 0 } else { nw.min(7680) };
            }
        }
        3 => {
            if st.edit_height == 0 && dir > 0 {
                st.edit_height = 720;
                if st.edit_width == 0 {
                    st.edit_width = 1280;
                }
            } else {
                let nh = st.edit_height + dir * step_px;
                st.edit_height = if nh < 240 { 0 } else { nh.min(4320) };
            }
        }
        4 => {
            update_config(|c| {
                let cur = c.widescreen_mode as i32;
                c.widescreen_mode = WidescreenMode::from_i32((cur + dir + 3) % 3);
            });
            action = OverlayAction::RefreshWidescreen;
        }
        5 => {
            update_config(|c| {
                if shift {
                    c.target_fps = (c.target_fps + dir * 60).clamp(60, 1000);
                } else {
                    c.target_fps = step_fps_preset(c.target_fps, dir);
                }
            });
            action = OverlayAction::ApplyFpsCap;
        }
        6 => {
            update_config(|c| c.show_fps_counter = !c.show_fps_counter);
        }
        7 => {
            update_config(|c| {
                let cur = c.reflex_mode as i32;
                c.reflex_mode = ReflexMode::from_i32((cur + dir + 3) % 3);
            });
            action = OverlayAction::ApplyReflex;
        }
        8 => {
            update_config(|c| c.hdr_enabled = !c.hdr_enabled);
        }
        9 => {
            let delta = if shift { 100.0 } else { 25.0 } * dir as f32;
            update_config(|c| {
                let base = if c.hdr_peak_nits <= 0.0 {
                    if c.detected_max_nits >= 200.0 {
                        c.detected_max_nits
                    } else {
                        800.0
                    }
                } else {
                    c.hdr_peak_nits
                };
                let next = base + delta;
                c.hdr_peak_nits = if next < 200.0 { 0.0 } else { next.min(4000.0) };
            });
        }
        10 => {
            let delta = if shift { 50.0 } else { 10.0 } * dir as f32;
            update_config(|c| {
                c.hdr_paper_white_nits = (c.hdr_paper_white_nits + delta).clamp(80.0, 1000.0);
            });
        }
        11 => {
            let delta = if shift { 0.25 } else { 0.05 } * dir as f32;
            update_config(|c| {
                c.hdr_highlight_boost =
                    ((c.hdr_highlight_boost + delta) * 100.0).round() / 100.0;
                c.hdr_highlight_boost = c.hdr_highlight_boost.clamp(0.0, 2.5);
            });
        }
        12 => {
            let delta = if shift { 0.15 } else { 0.05 } * dir as f32;
            update_config(|c| {
                c.hdr_saturation = ((c.hdr_saturation + delta) * 100.0).round() / 100.0;
                c.hdr_saturation = c.hdr_saturation.clamp(0.5, 2.0);
            });
        }
        13 => {
            let delta = if shift { 0.15 } else { 0.05 } * dir as f32;
            update_config(|c| {
                c.hdr_gamma = ((c.hdr_gamma + delta) * 100.0).round() / 100.0;
                c.hdr_gamma = c.hdr_gamma.clamp(0.5, 2.0);
            });
        }
        14 => {
            let delta = if shift { 0.20 } else { 0.05 } * dir as f32;
            update_config(|c| {
                c.hdr_glow = ((c.hdr_glow + delta) * 100.0).round() / 100.0;
                c.hdr_glow = c.hdr_glow.clamp(0.0, 1.5);
            });
        }
        _ => {}
    }
    action
}

/// Apply any pending display/resolution changes and save ALL settings to SuperHexagonHDR.ini.
fn apply_and_save_all(st: &mut OverlayState) -> OverlayAction {
    let w = st.edit_width;
    let h = st.edit_height;
    let dm = st.edit_display_mode;

    let prev = get_config();
    let display_changed = prev.display_mode != dm || prev.width != w || prev.height != h;

    let cfg = update_config(|c| {
        c.display_mode = dm;
        c.width = w;
        c.height = h;
    });

    let save_ok = save_config(&cfg).is_ok();
    st.toast_text = match (display_changed, save_ok) {
        (true, true) => {
            if w > 0 && h > 0 {
                format!("APPLIED & SAVED ({}X{})", w, h)
            } else {
                format!("APPLIED & SAVED ({})", dm.label())
            }
        }
        (false, true) => "SETTINGS SAVED TO INI".to_string(),
        (_, false) => "ERROR SAVING INI".to_string(),
    };
    st.toast_until = Some(Instant::now() + std::time::Duration::from_secs(3));

    if display_changed {
        OverlayAction::ApplyDisplayAndResolution
    } else {
        OverlayAction::None
    }
}

pub fn handle_key(scancode: i32, keymod: u16) -> (bool, OverlayAction) {
    let shift = (keymod & 0x0003) != 0;
    let ctrl = (keymod & 0x00C0) != 0;
    let alt = (keymod & 0x0300) != 0;

    if scancode == SDL_SCANCODE_F1 || scancode == SDL_SCANCODE_INSERT {
        toggle_visible();
        return (true, OverlayAction::None);
    }
    if scancode == SDL_SCANCODE_F2 {
        let cfg = update_config(|c| c.hdr_enabled = !c.hdr_enabled);
        let _ = save_config(&cfg);
        show_toast(
            if cfg.hdr_enabled {
                if cfg.active_swapchain_hdr {
                    "HDR10 PQ - ENABLED"
                } else {
                    "HDR10 PQ - ENABLE WINDOWS HDR"
                }
            } else {
                "HDR10 PQ - DISABLED"
            },
            3,
        );
        return (true, OverlayAction::None);
    }
    if scancode == SDL_SCANCODE_F3 {
        let cfg = update_config(|c| {
            c.widescreen_mode = match c.widescreen_mode {
                WidescreenMode::NativeWide => WidescreenMode::CenteredHud,
                WidescreenMode::CenteredHud => WidescreenMode::Vanilla,
                WidescreenMode::Vanilla => WidescreenMode::NativeWide,
            };
        });
        let _ = save_config(&cfg);
        show_toast(&format!("WIDESCREEN - {}", cfg.widescreen_mode.label()), 3);
        return (true, OverlayAction::RefreshWidescreen);
    }
    if alt && (scancode == SDL_SCANCODE_RETURN || scancode == SDL_SCANCODE_KP_ENTER) {
        let cfg = update_config(|c| {
            c.display_mode = match c.display_mode {
                DisplayMode::Borderless => DisplayMode::Windowed,
                DisplayMode::Windowed => DisplayMode::Borderless,
            };
        });
        let _ = save_config(&cfg);
        with_overlay(|st| st.edit_display_mode = cfg.display_mode);
        show_toast(&format!("DISPLAY - {}", cfg.display_mode.label()), 3);
        return (true, OverlayAction::ApplyDisplayAndResolution);
    }

    if !is_visible() {
        return (false, OverlayAction::None);
    }

    if scancode == SDL_SCANCODE_ESCAPE {
        toggle_visible();
        return (true, OverlayAction::None);
    }

    let mut action = OverlayAction::None;
    with_overlay(|st| match scancode {
        SDL_SCANCODE_UP | SDL_SCANCODE_W => {
            st.selected = if st.selected == 0 {
                MENU_ITEM_COUNT - 1
            } else {
                st.selected - 1
            };
        }
        SDL_SCANCODE_DOWN | SDL_SCANCODE_S => {
            st.selected = (st.selected + 1) % MENU_ITEM_COUNT;
        }
        SDL_SCANCODE_LEFT | SDL_SCANCODE_A | SDL_SCANCODE_RIGHT | SDL_SCANCODE_D => {
            let dir = if scancode == SDL_SCANCODE_RIGHT || scancode == SDL_SCANCODE_D {
                1
            } else {
                -1
            };
            action = adjust_item(st, st.selected, dir, shift, ctrl);
        }
        SDL_SCANCODE_SPACE | SDL_SCANCODE_RETURN | SDL_SCANCODE_KP_ENTER => {
            // Space / Enter ALWAYS applies pending display changes and saves settings to SuperHexagonHDR.ini!
            action = apply_and_save_all(st);
        }
        _ => {}
    });

    (true, action)
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct UiVertex {
    pub x: f32,
    pub y: f32,
    pub u: f32,
    pub v: f32,
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

pub struct UiBatch {
    pub verts: Vec<UiVertex>,
    pub screen_w: f32,
    pub screen_h: f32,
    white_uv: (f32, f32, f32, f32),
}

impl UiBatch {
    pub fn new(w: f32, h: f32) -> Self {
        let atlas = get_font_atlas();
        Self {
            verts: Vec::with_capacity(8192),
            screen_w: w.max(1.0),
            screen_h: h.max(1.0),
            white_uv: atlas.white_uv,
        }
    }

    #[inline]
    fn to_ndc(&self, x: f32, y: f32) -> (f32, f32) {
        ((x / self.screen_w) * 2.0 - 1.0, 1.0 - (y / self.screen_h) * 2.0)
    }

    fn push_tri(&mut self, p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), col: [f32; 4]) {
        let (x0, y0) = self.to_ndc(p0.0, p0.1);
        let (x1, y1) = self.to_ndc(p1.0, p1.1);
        let (x2, y2) = self.to_ndc(p2.0, p2.1);
        let (u, v, _, _) = self.white_uv;
        let [r, g, b, a] = col;
        self.verts.push(UiVertex { x: x0, y: y0, u, v, r, g, b, a });
        self.verts.push(UiVertex { x: x1, y: y1, u, v, r, g, b, a });
        self.verts.push(UiVertex { x: x2, y: y2, u, v, r, g, b, a });
    }

    fn push_poly4(
        &mut self,
        tl: (f32, f32),
        tr: (f32, f32),
        br: (f32, f32),
        bl: (f32, f32),
        col: [f32; 4],
    ) {
        self.push_tri(tl, tr, bl, col);
        self.push_tri(tr, br, bl, col);
    }

    fn push_uv_quad(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        u0: f32,
        v0: f32,
        u1: f32,
        v1: f32,
        col: [f32; 4],
    ) {
        let (x0, y0) = self.to_ndc(x, y);
        let (x1, y1) = self.to_ndc(x + w, y + h);
        let [r, g, b, a] = col;

        let tl = UiVertex { x: x0, y: y0, u: u0, v: v0, r, g, b, a };
        let tr = UiVertex { x: x1, y: y0, u: u1, v: v0, r, g, b, a };
        let bl = UiVertex { x: x0, y: y1, u: u0, v: v1, r, g, b, a };
        let br = UiVertex { x: x1, y: y1, u: u1, v: v1, r, g, b, a };

        self.verts.push(tl);
        self.verts.push(tr);
        self.verts.push(bl);
        self.verts.push(tr);
        self.verts.push(br);
        self.verts.push(bl);
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, col: [f32; 4]) {
        self.push_poly4((x, y), (x + w, y), (x + w, y + h), (x, y + h), col);
    }

    fn trapezoid_box(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        border_y: f32,
        border_col: [f32; 4],
        fill_col: [f32; 4],
        shadow: f32,
    ) {
        let border_x = border_y * 1.35;
        let ox0 = x0 - border_x;
        let oy0 = y0 - border_y;
        let ox1 = x1 + border_x;
        let oy1 = y1 + border_y;
        let o_slant = (oy1 - oy0) * TAN30;

        if shadow > 0.5 {
            let sx = shadow * 0.7;
            let sy = shadow;
            self.push_poly4(
                (ox0 + sx, oy0 + sy),
                (ox1 + sx, oy0 + sy),
                (ox1 - o_slant + sx, oy1 + sy),
                (ox0 + o_slant + sx, oy1 + sy),
                [0.0, 0.0, 0.0, 0.65],
            );
        }

        self.push_poly4(
            (ox0, oy0),
            (ox1, oy0),
            (ox1 - o_slant, oy1),
            (ox0 + o_slant, oy1),
            border_col,
        );

        let i_slant = (y1 - y0) * TAN30;
        self.push_poly4(
            (x0, y0),
            (x1, y0),
            (x1 - i_slant, y1),
            (x0 + i_slant, y1),
            fill_col,
        );
    }

    fn parallelogram_box(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        border: f32,
        border_col: [f32; 4],
        fill_col: [f32; 4],
    ) {
        let slant = (y1 - y0) * TAN30 * 0.55;
        let ox0 = x0 - border;
        let oy0 = y0 - border;
        let ox1 = x1 + border;
        let oy1 = y1 + border;
        let o_slant = (oy1 - oy0) * TAN30 * 0.55;
        self.push_poly4(
            (ox0, oy0),
            (ox1, oy0),
            (ox1 - o_slant, oy1),
            (ox0 - o_slant, oy1),
            border_col,
        );
        self.push_poly4(
            (x0, y0),
            (x1, y0),
            (x1 - slant, y1),
            (x0 - slant, y1),
            fill_col,
        );
    }

    fn corner_badge_top_left(
        &mut self,
        top_w: f32,
        inner_h: f32,
        border_h: f32,
        border_col: [f32; 4],
        fill_col: [f32; 4],
    ) {
        let total_h = inner_h + border_h;
        let border_x = border_h / 0.8660254;
        let outer_top_w = top_w + border_x;
        let outer_bot_w = (outer_top_w - total_h * TAN30).max(0.0);
        self.push_poly4(
            (0.0, 0.0),
            (outer_top_w, 0.0),
            (outer_bot_w, total_h),
            (0.0, total_h),
            border_col,
        );
        let inner_bot_w = (top_w - inner_h * TAN30).max(0.0);
        self.push_poly4(
            (0.0, 0.0),
            (top_w, 0.0),
            (inner_bot_w, inner_h),
            (0.0, inner_h),
            fill_col,
        );
    }

    fn corner_badge_top_right(
        &mut self,
        top_w: f32,
        inner_h: f32,
        border_h: f32,
        border_col: [f32; 4],
        fill_col: [f32; 4],
    ) {
        let sw = self.screen_w;
        let total_h = inner_h + border_h;
        let border_x = border_h / 0.8660254;
        let outer_top_x = sw - (top_w + border_x);
        let outer_bot_x = outer_top_x + total_h * TAN30;
        self.push_poly4(
            (outer_top_x, 0.0),
            (sw, 0.0),
            (sw, total_h),
            (outer_bot_x, total_h),
            border_col,
        );
        let inner_top_x = sw - top_w;
        let inner_bot_x = inner_top_x + inner_h * TAN30;
        self.push_poly4(
            (inner_top_x, 0.0),
            (sw, 0.0),
            (sw, inner_h),
            (inner_bot_x, inner_h),
            fill_col,
        );
    }

    fn corner_badge_bottom_right(
        &mut self,
        bot_w: f32,
        inner_h: f32,
        border_h: f32,
        border_col: [f32; 4],
        fill_col: [f32; 4],
    ) {
        let sw = self.screen_w;
        let sh = self.screen_h;
        let total_h = inner_h + border_h;
        let border_x = border_h / 0.8660254;
        let outer_bot_x = sw - (bot_w + border_x);
        let outer_top_x = outer_bot_x + total_h * TAN30;
        self.push_poly4(
            (outer_top_x, sh - total_h),
            (sw, sh - total_h),
            (sw, sh),
            (outer_bot_x, sh),
            border_col,
        );
        let inner_bot_x = sw - bot_w;
        let inner_top_x = inner_bot_x + inner_h * TAN30;
        self.push_poly4(
            (inner_top_x, sh - inner_h),
            (sw, sh - inner_h),
            (sw, sh),
            (inner_bot_x, sh),
            fill_col,
        );
    }

    fn arrow_tri(&mut self, cx: f32, cy: f32, size: f32, dir: f32, col: [f32; 4]) {
        let hw = size * 0.45;
        let hh = size * 0.48;
        let tip = (cx + dir * hw, cy);
        let top = (cx - dir * hw, cy - hh);
        let bot = (cx - dir * hw, cy + hh);
        self.push_tri(tip, top, bot, col);
    }

    pub fn text(&mut self, x: f32, y: f32, px_h: f32, s: &str, col: [f32; 4]) {
        let mut cx = x;
        for b in s.bytes() {
            if let Some(g) = glyph_for(b) {
                if g.w > 0.0 && g.h > 0.0 {
                    let gx = cx + g.bearing_x * px_h;
                    let gy = y + g.bearing_y * px_h;
                    let gw = g.w * px_h;
                    let gh = g.h * px_h;
                    self.push_uv_quad(gx, gy, gw, gh, g.u0, g.v0, g.u1, g.v1, col);
                }
                cx += g.advance * px_h;
            } else {
                cx += 0.55 * px_h;
            }
        }
    }

    pub fn text_centered(&mut self, cx: f32, y: f32, px_h: f32, s: &str, col: [f32; 4]) {
        let w = measure_text(s, px_h);
        self.text(cx - w * 0.5, y, px_h, s, col);
    }

    pub fn text_centered_fit(
        &mut self,
        cx: f32,
        cy: f32,
        max_w: f32,
        base_h: f32,
        s: &str,
        col: [f32; 4],
    ) {
        let w = measure_text(s, base_h);
        let h = if w > max_w && w > 1.0 {
            base_h * (max_w / w)
        } else {
            base_h
        };
        self.text_centered(cx, cy - h * 0.5, h, s, col);
    }

    pub fn text_left_fit(
        &mut self,
        x: f32,
        cy: f32,
        max_w: f32,
        base_h: f32,
        s: &str,
        col: [f32; 4],
    ) {
        let w = measure_text(s, base_h);
        let h = if w > max_w && w > 1.0 {
            base_h * (max_w / w)
        } else {
            base_h
        };
        self.text(x, cy - h * 0.5, h, s, col);
    }
}

pub fn build_overlay_vertices(
    swap_w: f32,
    swap_h: f32,
    cfg: &ModConfig,
    on_main_menu: bool,
) -> Vec<UiVertex> {
    let mut batch = UiBatch::new(swap_w, swap_h);

    let (visible, selected, preset_idx, edit_w, edit_h, edit_dm, toast) = with_overlay(|st| {
        let toast = if let Some(until) = st.toast_until {
            if Instant::now() < until {
                Some(st.toast_text.clone())
            } else {
                st.toast_until = None;
                None
            }
        } else {
            None
        };
        (
            st.visible,
            st.selected,
            st.preset_idx,
            st.edit_width,
            st.edit_height,
            st.edit_display_mode,
            toast,
        )
    });

    // Exact Super Hexagon Main Menu corner badge metrics (measured 1:1 from ESC - QUIT)
    let badge_inner_h = swap_h * (30.0 / 480.0);
    let badge_border_h = (swap_h * (4.0 / 480.0)).max(2.0);
    let badge_font_h = swap_h * (15.5 / 480.0);

    // 1. Native Main Menu Top-Left Badge: "F1 - SETTINGS" (exact 1:1 mirror of "ESC - QUIT")
    if on_main_menu && !visible {
        let label = "F1 - SETTINGS";
        let text_w = measure_text(label, badge_font_h);
        let pad_l = badge_inner_h * 0.42;
        let slant_extra = badge_inner_h * TAN30;
        let top_w = pad_l + text_w + pad_l + slant_extra;

        let fill_col = [68.0 / 255.0, 68.0 / 255.0, 68.0 / 255.0, 1.0];
        let border_col = [105.0 / 255.0, 105.0 / 255.0, 105.0 / 255.0, 1.0];

        batch.corner_badge_top_left(top_w, badge_inner_h, badge_border_h, border_col, fill_col);

        let text_y = (badge_inner_h - badge_font_h) * 0.5;
        batch.text(pad_l, text_y, badge_font_h, label, [1.0, 1.0, 1.0, 1.0]);
    }

    // 2. Optional sleek native FPS counter (bottom-right corner so it never collides with HUD)
    if cfg.show_fps_counter && cfg.measured_fps > 0.5 && !visible {
        let fps_txt = format!("{:.0} FPS", cfg.measured_fps);
        let fh = swap_h * (13.0 / 480.0);
        let inner_h = swap_h * (23.0 / 480.0);
        let border_h = (swap_h * (3.0 / 480.0)).max(2.0);
        let tw = measure_text(&fps_txt, fh);
        let pad = inner_h * 0.45;
        let bot_w = tw + pad * 2.0 + inner_h * TAN30;
        batch.corner_badge_bottom_right(
            bot_w,
            inner_h,
            border_h,
            [0.45, 0.45, 0.45, 0.92],
            [0.14, 0.14, 0.14, 0.88],
        );
        batch.text(
            swap_w - tw - pad,
            swap_h - inner_h + (inner_h - fh) * 0.5,
            fh,
            &fps_txt,
            [1.0, 1.0, 1.0, 1.0],
        );
    }

    if !visible {
        // Show toast at top-center when menu is closed
        if let Some(msg) = toast {
            let th = swap_h * (13.5 / 480.0);
            let tw = measure_text(&msg, th);
            let box_h = swap_h * (26.0 / 480.0);
            let border = (swap_h * (3.0 / 480.0)).max(2.0);
            let half_w = tw * 0.5 + box_h * 0.85 + box_h * TAN30;
            let cx = swap_w * 0.5;
            let ty = swap_h * (18.0 / 480.0);
            batch.trapezoid_box(
                cx - half_w,
                ty,
                cx + half_w,
                ty + box_h,
                border,
                [0.75, 0.75, 0.75, 0.96],
                [0.15, 0.15, 0.15, 0.94],
                border * 1.5,
            );
            batch.text_centered(cx, ty + (box_h - th) * 0.5, th, &msg, [1.0, 1.0, 1.0, 1.0]);
        }
        return batch.verts;
    }

    // =========================================================================
    // 3. NATIVE SUPER HEXAGON SETTINGS SCREEN (100% KEYBOARD-DRIVEN)
    // =========================================================================
    // Light dim over the clean rotating 3D hexagonal background (background HUD/text is hidden!)
    batch.rect(0.0, 0.0, swap_w, swap_h, [0.0, 0.0, 0.0, 0.34]);

    // Top-left corner badge: "ESC - BACK"
    {
        let back_label = "ESC - BACK";
        let tw = measure_text(back_label, badge_font_h);
        let pad_l = badge_inner_h * 0.42;
        let top_w = pad_l + tw + pad_l + badge_inner_h * TAN30;
        batch.corner_badge_top_left(
            top_w,
            badge_inner_h,
            badge_border_h,
            [0.45, 0.45, 0.45, 1.0],
            [0.24, 0.24, 0.24, 1.0],
        );
        batch.text(
            pad_l,
            (badge_inner_h - badge_font_h) * 0.5,
            badge_font_h,
            back_label,
            [1.0, 1.0, 1.0, 1.0],
        );
    }

    // Top-right corner status badge: live Resolution + FPS + HDR10 PQ telemetry
    {
        let fps_str = if cfg.measured_fps > 0.5 {
            format!("{:.0} FPS", cfg.measured_fps)
        } else {
            format!("{} FPS", cfg.target_fps)
        };
        let hdr_tag = if cfg.active_swapchain_hdr && cfg.hdr_enabled {
            "HDR10 PQ"
        } else if cfg.active_swapchain_hdr {
            "SDR REF"
        } else {
            "SDR"
        };
        let status = format!(
            "{}X{} - {} - {}",
            cfg.current_width, cfg.current_height, fps_str, hdr_tag
        );
        let sh_font = swap_h * (13.0 / 480.0);
        let tw = measure_text(&status, sh_font);
        let pad_r = badge_inner_h * 0.42;
        let top_w = pad_r + tw + pad_r + badge_inner_h * TAN30;
        batch.corner_badge_top_right(
            top_w,
            badge_inner_h,
            badge_border_h,
            [0.45, 0.45, 0.45, 1.0],
            [0.20, 0.20, 0.20, 1.0],
        );
        batch.text(
            swap_w - tw - pad_r,
            (badge_inner_h - sh_font) * 0.5,
            sh_font,
            &status,
            [0.88, 0.88, 0.88, 1.0],
        );
    }

    // Centered Header Trapezoid: "SETTINGS" (or toast confirmation right inside the header!)
    let cx = swap_w * 0.5;
    let title_font_h = swap_h * (22.0 / 480.0);
    let title_box_h = swap_h * (36.0 / 480.0);
    let title_y = swap_h * (28.0 / 480.0);
    let border_std = (swap_h * (3.2 / 480.0)).max(2.0);
    let header_label = toast.as_deref().unwrap_or("SETTINGS");
    let title_tw = measure_text(header_label, title_font_h);
    let title_half_w = (title_tw * 0.5 + swap_h * (46.0 / 480.0)).max(swap_h * (130.0 / 480.0));
    batch.trapezoid_box(
        cx - title_half_w,
        title_y,
        cx + title_half_w,
        title_y + title_box_h,
        border_std,
        if toast.is_some() {
            [0.95, 0.95, 0.95, 1.0]
        } else {
            [0.62, 0.62, 0.62, 1.0]
        },
        if toast.is_some() {
            [0.30, 0.30, 0.30, 0.98]
        } else {
            [0.22, 0.22, 0.22, 0.96]
        },
        border_std * 2.0,
    );
    batch.text_centered_fit(
        cx,
        title_y + title_box_h * 0.5,
        title_half_w * 1.65,
        title_font_h,
        header_label,
        [1.0, 1.0, 1.0, 1.0],
    );

    // Main Settings Panel
    let panel_w = (swap_h * (690.0 / 480.0)).min(swap_w * 0.88);
    let panel_x0 = cx - panel_w * 0.5;
    let panel_x1 = cx + panel_w * 0.5;
    let panel_y0 = swap_h * (78.0 / 480.0);
    let panel_y1 = swap_h * (442.0 / 480.0);
    let panel_h = panel_y1 - panel_y0;
    let panel_pad_y = panel_h * 0.03;
    let row_h = (panel_h - panel_pad_y * 2.0) / MENU_ITEM_COUNT as f32;
    let row_font_h = (row_h * 0.50).clamp(11.0, swap_h * (13.2 / 480.0));

    // Drop shadow + outer grey frame + inner charcoal panel
    let sh_off = border_std * 2.2;
    batch.rect(
        panel_x0 - border_std + sh_off * 0.6,
        panel_y0 - border_std + sh_off,
        panel_w + border_std * 2.0,
        panel_h + border_std * 2.0,
        [0.0, 0.0, 0.0, 0.58],
    );
    batch.rect(
        panel_x0 - border_std,
        panel_y0 - border_std,
        panel_w + border_std * 2.0,
        panel_h + border_std * 2.0,
        [0.44, 0.44, 0.44, 0.96],
    );
    batch.rect(panel_x0, panel_y0, panel_w, panel_h, [0.11, 0.11, 0.11, 0.94]);

    let preset_label = RESOLUTION_PRESETS
        .get(preset_idx)
        .map(|p| p.2)
        .unwrap_or("CUSTOM");
    let w_str = if edit_w == 0 {
        "AUTO".to_string()
    } else {
        format!("{} PX", edit_w)
    };
    let h_str = if edit_h == 0 {
        "AUTO".to_string()
    } else {
        format!("{} PX", edit_h)
    };

    let reflex_val = if cfg.reflex_nvapi_supported || cfg.reflex_mode == ReflexMode::Off {
        cfg.reflex_mode.label().to_string()
    } else {
        format!("{} (DXGI)", cfg.reflex_mode.label())
    };

    let rows: [(&str, String, bool); MENU_ITEM_COUNT] = [
        ("DISPLAY MODE", edit_dm.label().to_string(), false),
        ("RESOLUTION PRESET", preset_label.to_string(), false),
        ("CUSTOM WIDTH (SHIFT 100)", w_str, false),
        ("CUSTOM HEIGHT (SHIFT 100)", h_str, false),
        ("WIDESCREEN / ULTRAWIDE", cfg.widescreen_mode.label().to_string(), false),
        (
            "FPS CAP",
            if cfg.target_fps >= 1000 {
                "1000 FPS (MAX)".to_string()
            } else {
                format!("{} FPS", cfg.target_fps)
            },
            false,
        ),
        (
            "FPS COUNTER",
            if cfg.show_fps_counter { "ON".into() } else { "OFF".into() },
            false,
        ),
        ("NVIDIA REFLEX", reflex_val, false),
        (
            "HDR10 PQ OUTPUT",
            if cfg.hdr_enabled { "ON".into() } else { "OFF".into() },
            false,
        ),
        (
            "HDR10 PEAK NITS",
            if cfg.hdr_peak_nits <= 0.0 {
                let eff = if cfg.detected_max_nits >= 200.0 {
                    cfg.detected_max_nits
                } else {
                    800.0
                };
                format!("AUTO ({:.0} NITS)", eff)
            } else {
                format!("{:.0} NITS", cfg.hdr_peak_nits)
            },
            false,
        ),
        (
            "HDR10 PAPER WHITE",
            format!("{:.0} NITS", cfg.hdr_paper_white_nits),
            false,
        ),
        (
            "HDR10 HIGHLIGHT BOOST",
            format!("{:.2}", cfg.hdr_highlight_boost),
            false,
        ),
        (
            "HDR10 SATURATION",
            format!("{:.2}", cfg.hdr_saturation),
            false,
        ),
        ("HDR10 GAMMA", format!("{:.2}", cfg.hdr_gamma), false),
        ("HDR10 NEON GLOW", format!("{:.2}", cfg.hdr_glow), false),
        ("APPLY & SAVE SETTINGS", String::new(), true),
    ];

    let inner_margin_x = panel_w * 0.042;
    let label_x = panel_x0 + inner_margin_x;
    let val_zone_x0 = panel_x0 + panel_w * 0.47;
    let val_zone_x1 = panel_x1 - inner_margin_x;
    let val_center_x = (val_zone_x0 + val_zone_x1) * 0.5;
    let row_border = (swap_h * (1.8 / 480.0)).max(1.5);

    for (i, (label, val, is_action)) in rows.iter().enumerate() {
        let ry0 = panel_y0 + panel_pad_y + i as f32 * row_h;
        let ry1 = ry0 + row_h;
        let rcy = (ry0 + ry1) * 0.5;
        let is_sel = i == selected;

        let box_x0 = panel_x0 + inner_margin_x * 0.55;
        let box_x1 = panel_x1 - inner_margin_x * 0.55;
        let box_y0 = ry0 + row_h * 0.07;
        let box_y1 = ry1 - row_h * 0.07;

        if *is_action {
            let (b_col, f_col, t_col) = if is_sel {
                (
                    [0.95, 0.95, 0.95, 1.0],
                    [0.34, 0.34, 0.34, 1.0],
                    [1.0, 1.0, 1.0, 1.0],
                )
            } else {
                (
                    [0.42, 0.42, 0.42, 0.95],
                    [0.18, 0.18, 0.18, 0.95],
                    [0.82, 0.82, 0.82, 1.0],
                )
            };
            batch.trapezoid_box(
                panel_x0 + panel_w * 0.14,
                box_y0,
                panel_x1 - panel_w * 0.14,
                box_y1,
                row_border,
                b_col,
                f_col,
                0.0,
            );
            batch.text_centered(cx, rcy - row_font_h * 0.5, row_font_h, label, t_col);
        } else {
            if is_sel {
                batch.parallelogram_box(
                    box_x0,
                    box_y0,
                    box_x1,
                    box_y1,
                    row_border,
                    [0.90, 0.90, 0.90, 1.0],
                    [0.30, 0.30, 0.30, 0.96],
                );
            } else if i % 2 == 1 {
                batch.rect(
                    box_x0,
                    box_y0,
                    box_x1 - box_x0,
                    box_y1 - box_y0,
                    [1.0, 1.0, 1.0, 0.025],
                );
            }

            let lcol = if is_sel {
                [1.0, 1.0, 1.0, 1.0]
            } else {
                [0.72, 0.72, 0.72, 1.0]
            };
            let vcol = if is_sel {
                [1.0, 1.0, 1.0, 1.0]
            } else {
                [0.88, 0.88, 0.88, 1.0]
            };

            let arrow_sz = row_font_h * 0.85;
            let arrow_col = if is_sel {
                [1.0, 1.0, 1.0, 1.0]
            } else {
                [0.45, 0.45, 0.45, 0.8]
            };
            let arrow_pad = arrow_sz * 0.85;
            let label_max_w = (val_zone_x0 - label_x - row_font_h * 0.8).max(40.0);
            let val_max_w = (val_zone_x1 - val_zone_x0 - arrow_pad * 3.4).max(40.0);

            batch.text_left_fit(label_x, rcy, label_max_w, row_font_h, label, lcol);
            batch.text_centered_fit(val_center_x, rcy, val_max_w, row_font_h, val, vcol);

            batch.arrow_tri(val_zone_x0 + arrow_pad, rcy, arrow_sz, -1.0, arrow_col);
            batch.arrow_tri(val_zone_x1 - arrow_pad, rcy, arrow_sz, 1.0, arrow_col);
        }
    }

    // Bottom footer matching "PRESS SPACE TO SELECT" on the Main Menu
    let foot_h = swap_h * (13.0 / 480.0);
    let foot_y = swap_h * (456.0 / 480.0);
    batch.text_centered(
        cx,
        foot_y,
        foot_h,
        "ARROWS TO ADJUST  -  SPACE TO SAVE  -  ESC TO CLOSE",
        [0.92, 0.92, 0.92, 1.0],
    );

    batch.verts
}

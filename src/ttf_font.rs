use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::OnceLock;

use windows::core::PCWSTR;
use windows::Win32::Graphics::Gdi::{
    AddFontMemResourceEx, CreateCompatibleDC, CreateFontW, DeleteDC, DeleteObject,
    GetGlyphOutlineW, GetTextMetricsW, SelectObject, ANTIALIASED_QUALITY, CLIP_DEFAULT_PRECIS,
    DEFAULT_CHARSET, DEFAULT_PITCH, FF_DONTCARE, FIXED, FW_NORMAL, GGO_GRAY8_BITMAP,
    GLYPHMETRICS, MAT2, OUT_TT_ONLY_PRECIS, TEXTMETRICW,
};

use crate::config::{exe_dir, log_line};
use crate::font8x8;

pub const TTF_ATLAS_W: usize = 2048;
pub const TTF_ATLAS_H: usize = 1024;
const RASTER_PX: i32 = 96;
const FIRST_CH: u8 = 32;
const LAST_CH: u8 = 126;
const GLYPH_COUNT: usize = (LAST_CH - FIRST_CH + 1) as usize;

#[derive(Clone, Copy, Default)]
pub struct GlyphInfo {
    pub valid: bool,
    pub u0: f32,
    pub v0: f32,
    pub u1: f32,
    pub v1: f32,
    pub w: f32,        // normalized to cap_height = 1.0
    pub h: f32,        // normalized to cap_height = 1.0
    pub bearing_x: f32,
    pub bearing_y: f32, // distance from top of cap box down to top of glyph
    pub advance: f32,
}

pub struct FontAtlasData {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
    pub glyphs: [GlyphInfo; GLYPH_COUNT],
    pub white_uv: (f32, f32, f32, f32),
    pub is_ttf: bool,
}

static FONT_ATLAS: OnceLock<FontAtlasData> = OnceLock::new();

pub fn get_font_atlas() -> &'static FontAtlasData {
    FONT_ATLAS.get_or_init(build_native_font_atlas)
}

fn find_bumpitup_ttf() -> Option<PathBuf> {
    let dir = exe_dir();
    let candidates = [
        dir.join("data").join("fonts").join("bumpitup.ttf"),
        dir.join("fonts").join("bumpitup.ttf"),
        dir.join("bumpitup.ttf"),
    ];
    for p in candidates {
        if p.exists() {
            return Some(p);
        }
    }
    None
}

fn build_fallback_atlas() -> FontAtlasData {
    let rgba = font8x8::build_atlas_rgba();
    let mut glyphs = [GlyphInfo::default(); GLYPH_COUNT];
    for c in FIRST_CH..=LAST_CH {
        let idx = (c - FIRST_CH) as usize;
        let gx = (idx % font8x8::ATLAS_COLS) * font8x8::GLYPH_W;
        let gy = (idx / font8x8::ATLAS_COLS) * font8x8::GLYPH_H;
        glyphs[idx] = GlyphInfo {
            valid: true,
            u0: gx as f32 / font8x8::ATLAS_W as f32,
            v0: gy as f32 / font8x8::ATLAS_H as f32,
            u1: (gx + font8x8::GLYPH_W) as f32 / font8x8::ATLAS_W as f32,
            v1: (gy + font8x8::GLYPH_H) as f32 / font8x8::ATLAS_H as f32,
            w: 1.0,
            h: 1.0,
            bearing_x: 0.0,
            bearing_y: 0.0,
            advance: 1.0,
        };
    }
    let white_uv = (
        (15 * font8x8::GLYPH_W + 2) as f32 / font8x8::ATLAS_W as f32,
        (5 * font8x8::GLYPH_H + 2) as f32 / font8x8::ATLAS_H as f32,
        (15 * font8x8::GLYPH_W + 6) as f32 / font8x8::ATLAS_W as f32,
        (5 * font8x8::GLYPH_H + 6) as f32 / font8x8::ATLAS_H as f32,
    );
    FontAtlasData {
        width: font8x8::ATLAS_W,
        height: font8x8::ATLAS_H,
        rgba,
        glyphs,
        white_uv,
        is_ttf: false,
    }
}

fn build_native_font_atlas() -> FontAtlasData {
    let Some(path) = find_bumpitup_ttf() else {
        log_line("bumpitup.ttf not found, using 8x8 fallback font");
        return build_fallback_atlas();
    };
    let Ok(font_bytes) = std::fs::read(&path) else {
        log_line("Failed reading bumpitup.ttf, using 8x8 fallback font");
        return build_fallback_atlas();
    };

    unsafe {
        let mut installed_count: u32 = 0;
        let font_handle = AddFontMemResourceEx(
            font_bytes.as_ptr() as *const c_void,
            font_bytes.len() as u32,
            None,
            &mut installed_count,
        );
        if font_handle.is_invalid() || installed_count == 0 {
            log_line("AddFontMemResourceEx failed for bumpitup.ttf, using fallback");
            return build_fallback_atlas();
        }

        let hdc = CreateCompatibleDC(None);
        if hdc.is_invalid() {
            return build_fallback_atlas();
        }

        // Exact family name inside Super Hexagon's data/fonts/bumpitup.ttf
        let face_w: Vec<u16> = "Bump it up fixed 0\0".encode_utf16().collect();
        let hfont = CreateFontW(
            -RASTER_PX,
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            OUT_TT_ONLY_PRECIS.0 as u32,
            CLIP_DEFAULT_PRECIS.0 as u32,
            ANTIALIASED_QUALITY.0 as u32,
            (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
            PCWSTR(face_w.as_ptr()),
        );
        if hfont.is_invalid() {
            let _ = DeleteDC(hdc);
            return build_fallback_atlas();
        }

        let prev_obj = SelectObject(hdc, hfont);
        let mut tm = TEXTMETRICW::default();
        let _ = GetTextMetricsW(hdc, &mut tm);

        let identity = MAT2 {
            eM11: FIXED { fract: 0, value: 1 },
            eM12: FIXED { fract: 0, value: 0 },
            eM21: FIXED { fract: 0, value: 0 },
            eM22: FIXED { fract: 0, value: 1 },
        };

        // Measure reference uppercase 'H' to normalize glyph sizes cleanly to cap_height = 1.0
        let mut h_gm = GLYPHMETRICS::default();
        let _ = GetGlyphOutlineW(
            hdc,
            b'H' as u32,
            GGO_GRAY8_BITMAP,
            &mut h_gm,
            0,
            None,
            &identity,
        );
        let cap_h = if h_gm.gmBlackBoxY > 0 {
            h_gm.gmBlackBoxY as f32
        } else {
            RASTER_PX as f32
        };
        let cap_top_y = if h_gm.gmptGlyphOrigin.y > 0 {
            h_gm.gmptGlyphOrigin.y as f32
        } else {
            tm.tmAscent as f32
        };

        let mut rgba = vec![0u8; TTF_ATLAS_W * TTF_ATLAS_H * 4];
        let mut glyphs = [GlyphInfo::default(); GLYPH_COUNT];

        // Solid 16x16 pure-white opaque block at (0..16, 0..16) for crisp vector UI geometry
        for y in 0..16 {
            for x in 0..16 {
                let off = (y * TTF_ATLAS_W + x) * 4;
                rgba[off] = 255;
                rgba[off + 1] = 255;
                rgba[off + 2] = 255;
                rgba[off + 3] = 255;
            }
        }
        let white_uv = (
            4.0 / TTF_ATLAS_W as f32,
            4.0 / TTF_ATLAS_H as f32,
            12.0 / TTF_ATLAS_W as f32,
            12.0 / TTF_ATLAS_H as f32,
        );

        let pad: usize = 4;
        let mut pen_x: usize = 24;
        let mut pen_y: usize = 4;
        let mut row_h: usize = 20;
        let mut loaded_glyphs = 0usize;

        for c in FIRST_CH..=LAST_CH {
            let idx = (c - FIRST_CH) as usize;
            if c == b' ' {
                // Match Super Hexagon's compact space size (spaceSize = 0.4 in Graphics::loadFonts)
                let mut gm = GLYPHMETRICS::default();
                let _ = GetGlyphOutlineW(
                    hdc,
                    b' ' as u32,
                    GGO_GRAY8_BITMAP,
                    &mut gm,
                    0,
                    None,
                    &identity,
                );
                let adv = if gm.gmCellIncX > 0 {
                    (gm.gmCellIncX as f32 / cap_h).clamp(0.38, 0.70)
                } else {
                    0.50
                };
                glyphs[idx] = GlyphInfo {
                    valid: true,
                    advance: adv,
                    ..Default::default()
                };
                continue;
            }

            let mut gm = GLYPHMETRICS::default();
            let buf_sz = GetGlyphOutlineW(
                hdc,
                c as u32,
                GGO_GRAY8_BITMAP,
                &mut gm,
                0,
                None,
                &identity,
            );
            if buf_sz == u32::MAX {
                continue;
            }

            let gw = gm.gmBlackBoxX as usize;
            let gh = gm.gmBlackBoxY as usize;
            if buf_sz == 0 || gw == 0 || gh == 0 {
                if gm.gmCellIncX > 0 {
                    glyphs[idx] = GlyphInfo {
                        valid: true,
                        advance: gm.gmCellIncX as f32 / cap_h,
                        ..Default::default()
                    };
                }
                continue;
            }

            let mut buf = vec![0u8; buf_sz as usize];
            let got = GetGlyphOutlineW(
                hdc,
                c as u32,
                GGO_GRAY8_BITMAP,
                &mut gm,
                buf_sz,
                Some(buf.as_mut_ptr() as *mut c_void),
                &identity,
            );
            if got == u32::MAX {
                continue;
            }

            if pen_x + gw + pad >= TTF_ATLAS_W {
                pen_x = pad;
                pen_y += row_h + pad;
                row_h = 0;
            }
            if pen_y + gh + pad >= TTF_ATLAS_H {
                break;
            }

            let stride = (gw + 3) & !3;
            for y in 0..gh {
                for x in 0..gw {
                    let level = buf[y * stride + x].min(64);
                    // GGO_GRAY8_BITMAP returns 0..64 alpha coverage
                    let alpha = ((level as u32 * 255 + 32) / 64).min(255) as u8;
                    let off = ((pen_y + y) * TTF_ATLAS_W + (pen_x + x)) * 4;
                    rgba[off] = 255;
                    rgba[off + 1] = 255;
                    rgba[off + 2] = 255;
                    rgba[off + 3] = alpha;
                }
            }

            // Use exact texel centers for bilinear filtering without bleeding
            let u0 = pen_x as f32 / TTF_ATLAS_W as f32;
            let v0 = pen_y as f32 / TTF_ATLAS_H as f32;
            let u1 = (pen_x + gw) as f32 / TTF_ATLAS_W as f32;
            let v1 = (pen_y + gh) as f32 / TTF_ATLAS_H as f32;

            // Match Super Hexagon's tight letterSpacing (~0.98)
            let adv = (gm.gmCellIncX as f32 / cap_h) * 0.98;
            glyphs[idx] = GlyphInfo {
                valid: true,
                u0,
                v0,
                u1,
                v1,
                w: gw as f32 / cap_h,
                h: gh as f32 / cap_h,
                bearing_x: gm.gmptGlyphOrigin.x as f32 / cap_h,
                bearing_y: (cap_top_y - gm.gmptGlyphOrigin.y as f32) / cap_h,
                advance: adv,
            };

            pen_x += gw + pad;
            if gh > row_h {
                row_h = gh;
            }
            loaded_glyphs += 1;
        }

        SelectObject(hdc, prev_obj);
        let _ = DeleteObject(hfont);
        let _ = DeleteDC(hdc);

        if loaded_glyphs < 26 {
            log_line(&format!(
                "Only {} glyphs rasterized from bumpitup.ttf, using fallback",
                loaded_glyphs
            ));
            return build_fallback_atlas();
        }

        log_line(&format!(
            "Loaded native Super Hexagon font 'Bump it up fixed 0' ({} glyphs @ {}px, cap_h={:.1})",
            loaded_glyphs, RASTER_PX, cap_h
        ));

        FontAtlasData {
            width: TTF_ATLAS_W,
            height: TTF_ATLAS_H,
            rgba,
            glyphs,
            white_uv,
            is_ttf: true,
        }
    }
}

/// Measure rendered width of text in pixels for a given cap height `px_h`.
pub fn measure_text(s: &str, px_h: f32) -> f32 {
    let atlas = get_font_atlas();
    let mut w = 0.0f32;
    for b in s.bytes() {
        let ch = normalize_char(b);
        if ch >= FIRST_CH && ch <= LAST_CH {
            let g = &atlas.glyphs[(ch - FIRST_CH) as usize];
            if g.valid {
                w += g.advance * px_h;
            } else {
                w += 0.55 * px_h;
            }
        }
    }
    w
}

/// Map characters missing from bumpitup.ttf (like `[`, `]`, `<`, `>`) to clean supported glyphs.
#[inline]
pub fn normalize_char(b: u8) -> u8 {
    match b {
        b'[' => b'(',
        b']' => b')',
        b'<' | b'>' => b' ',
        _ => b.to_ascii_uppercase(),
    }
}

pub fn glyph_for(b: u8) -> Option<&'static GlyphInfo> {
    let ch = normalize_char(b);
    if ch >= FIRST_CH && ch <= LAST_CH {
        let g = &get_font_atlas().glyphs[(ch - FIRST_CH) as usize];
        if g.valid {
            return Some(g);
        }
    }
    None
}

use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use windows::core::{Interface, GUID, HRESULT, PCSTR};
use windows::Win32::Foundation::{HMODULE, HWND, RECT};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{
    ID3DBlob, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST, D3D_PRIMITIVE_TOPOLOGY,
};
use windows::Win32::Graphics::Direct3D11::{
    ID3D11BlendState, ID3D11Buffer, ID3D11DepthStencilState, ID3D11Device, ID3D11DeviceContext,
    ID3D11InputLayout, ID3D11PixelShader, ID3D11RasterizerState, ID3D11RenderTargetView,
    ID3D11SamplerState, ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader,
    D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE,
    D3D11_BIND_VERTEX_BUFFER, D3D11_BLEND_DESC, D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_ONE,
    D3D11_BLEND_OP_ADD, D3D11_BLEND_SRC_ALPHA, D3D11_BUFFER_DESC, D3D11_COLOR_WRITE_ENABLE_ALL,
    D3D11_COMPARISON_NEVER, D3D11_CPU_ACCESS_WRITE, D3D11_CULL_NONE, D3D11_DEPTH_STENCIL_DESC,
    D3D11_FILL_SOLID, D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_FILTER_MIN_MAG_MIP_POINT,
    D3D11_INPUT_ELEMENT_DESC, D3D11_INPUT_PER_VERTEX_DATA, D3D11_MAP_WRITE_DISCARD,
    D3D11_MAPPED_SUBRESOURCE, D3D11_RASTERIZER_DESC, D3D11_RENDER_TARGET_BLEND_DESC,
    D3D11_SAMPLER_DESC, D3D11_SHADER_RESOURCE_VIEW_DESC, D3D11_SUBRESOURCE_DATA,
    D3D11_TEXTURE2D_DESC, D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_USAGE_DEFAULT, D3D11_USAGE_DYNAMIC,
    D3D11_USAGE_IMMUTABLE, D3D11_VIEWPORT,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020, DXGI_FORMAT, DXGI_FORMAT_R10G10B10A2_UNORM,
    DXGI_FORMAT_R32G32B32A32_FLOAT, DXGI_FORMAT_R32G32_FLOAT, DXGI_FORMAT_R8G8B8A8_UNORM,
    DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIFactory1, IDXGIFactory5, IDXGIOutput6, IDXGISwapChain, IDXGISwapChain3, IDXGISwapChain4,
    DXGI_FEATURE_PRESENT_ALLOW_TEARING, DXGI_HDR_METADATA_HDR10, DXGI_HDR_METADATA_TYPE_HDR10,
    DXGI_PRESENT_ALLOW_TEARING, DXGI_SWAP_CHAIN_COLOR_SPACE_SUPPORT_FLAG_PRESENT,
    DXGI_SWAP_CHAIN_DESC, DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING, DXGI_SWAP_EFFECT_FLIP_DISCARD,
};
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Memory::{VirtualProtect, PAGE_PROTECTION_FLAGS, PAGE_READWRITE};
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;

use crate::config::{get_config, log_line, update_config, DisplayMode};
use crate::hooks::is_on_main_menu;
use crate::overlay::{build_overlay_vertices, UiVertex};
use crate::reflex::{
    self, MARKER_PRESENT_END, MARKER_PRESENT_START, MARKER_RENDERSUBMIT_END,
    MARKER_RENDERSUBMIT_START,
};
use crate::ttf_font::get_font_atlas;

// Original function pointers
type FnCreateDxgiFactory1 = unsafe extern "system" fn(*const GUID, *mut *mut c_void) -> HRESULT;
type FnCreateSwapChain = unsafe extern "system" fn(
    *mut c_void,
    *mut c_void,
    *mut DXGI_SWAP_CHAIN_DESC,
    *mut *mut c_void,
) -> HRESULT;
type FnPresent = unsafe extern "system" fn(*mut c_void, u32, u32) -> HRESULT;
type FnGetBuffer =
    unsafe extern "system" fn(*mut c_void, u32, *const GUID, *mut *mut c_void) -> HRESULT;
type FnResizeBuffers =
    unsafe extern "system" fn(*mut c_void, u32, u32, u32, DXGI_FORMAT, u32) -> HRESULT;

static ORIG_CREATE_DXGI_FACTORY1: AtomicUsize = AtomicUsize::new(0);
static ORIG_CREATE_SWAP_CHAIN: AtomicUsize = AtomicUsize::new(0);
static ORIG_PRESENT: AtomicUsize = AtomicUsize::new(0);
static ORIG_GET_BUFFER: AtomicUsize = AtomicUsize::new(0);
static ORIG_RESIZE_BUFFERS: AtomicUsize = AtomicUsize::new(0);

static FACTORY_HOOKED: AtomicBool = AtomicBool::new(false);
static SWAPCHAIN_HOOKED: AtomicBool = AtomicBool::new(false);
static GAME_HWND: AtomicUsize = AtomicUsize::new(0);

pub fn get_game_hwnd() -> HWND {
    HWND(GAME_HWND.load(Ordering::Relaxed) as *mut c_void)
}

pub fn set_orig_create_dxgi_factory1(ptr: usize) {
    ORIG_CREATE_DXGI_FACTORY1.store(ptr, Ordering::SeqCst);
}

#[repr(C)]
#[derive(Clone, Copy)]
struct HdrParamsCB {
    paper_nits: f32,
    peak_nits: f32,
    highlight_boost: f32,
    saturation: f32,
    gamma: f32,
    glow_strength: f32,
    black_floor: f32,
    hdr_mode: f32, // 0 = SDR passthrough, 1 = HDR10 PQ SDR ref, 2 = full HDR10 PQ (BT.2020 ST.2084)
    texel_x: f32,
    texel_y: f32,
    _pad0: f32,
    _pad1: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct UiParamsCB {
    paper_nits: f32,
    is_hdr10_pq: f32,
    _pad0: f32,
    _pad1: f32,
}

const HDR_SHADER_SRC: &str = r#"
Texture2D SceneTex : register(t0);
SamplerState LinearSamp : register(s0);

cbuffer HdrParams : register(b0)
{
    float PaperNits;
    float PeakNits;
    float HighlightBoost;
    float Saturation;
    float GammaVal;
    float GlowStrength;
    float BlackFloor;
    float HdrMode;
    float TexelX;
    float TexelY;
    float _Pad0;
    float _Pad1;
};

struct VSOut
{
    float4 pos : SV_Position;
    float2 uv  : TEXCOORD0;
};

VSOut VSMain(uint vid : SV_VertexID)
{
    VSOut o;
    float2 p = float2((vid == 2) ? 3.0 : -1.0, (vid == 1) ? -3.0 : 1.0);
    o.pos = float4(p, 0.0, 1.0);
    o.uv  = float2(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return o;
}

float3 SrgbToLinear(float3 c)
{
    float3 lo = c / 12.92;
    float3 hi = pow(max((c + 0.055) / 1.055, 0.0), 2.4);
    return lerp(lo, hi, step(0.04045, c));
}

float Luma709(float3 c)
{
    return dot(c, float3(0.2126, 0.7152, 0.0722));
}

float Luma2020(float3 c)
{
    return dot(c, float3(0.2627, 0.6780, 0.0593));
}

// ITU-R BT.709 (sRGB) linear -> ITU-R BT.2020 linear (D65)
float3 Rec709ToRec2020(float3 c)
{
    float3 r;
    r.x = 0.6274039 * c.x + 0.3292830 * c.y + 0.0433131 * c.z;
    r.y = 0.0690973 * c.x + 0.9195404 * c.y + 0.0113623 * c.z;
    r.z = 0.0163914 * c.x + 0.0880133 * c.y + 0.8955953 * c.z;
    return r;
}

// SMPTE ST.2084 (PQ) OETF: linear nits (0..10000) -> PQ [0..1]
float3 LinearNitsToPQ(float3 nits)
{
    const float m1 = 0.1593017578125;      // 2610 / 16384
    const float m2 = 78.84375;             // 2523 / 32
    const float c1 = 0.8359375;            // 3424 / 4096
    const float c2 = 18.8515625;           // 2413 / 128
    const float c3 = 18.6875;              // 2392 / 128
    float3 y = saturate(nits / 10000.0);
    float3 ym1 = pow(y, m1);
    return pow(max((c1 + c2 * ym1) / (1.0 + c3 * ym1), 0.0), m2);
}

float3 SampleBright2020(float2 uv)
{
    float3 s = SceneTex.Sample(LinearSamp, uv).rgb;
    float3 lin = SrgbToLinear(saturate(s));
    float y = Luma709(lin);
    // Exclude achromatic white UI/HUD fonts (low chroma) so text always stays razor-sharp
    float mx = max(lin.r, max(lin.g, lin.b));
    float mn = min(lin.r, min(lin.g, lin.b));
    float chroma = mx - mn;
    float chromaMask = smoothstep(0.06, 0.22, chroma);
    float lumaMask = smoothstep(0.25, 0.85, y);
    return max(Rec709ToRec2020(lin), 0.0) * (chromaMask * lumaMask);
}

float4 PSMain(VSOut i) : SV_Target
{
    float4 src = SceneTex.Sample(LinearSamp, i.uv);
    if (HdrMode < 0.5)
    {
        return float4(src.rgb, 1.0);
    }

    float3 lin709 = SrgbToLinear(saturate(src.rgb));

    // HDR10 PQ SDR reference bypass (when user toggles HDR OFF via F2 on an HDR10 swapchain)
    if (HdrMode < 1.5)
    {
        float3 nits2020 = max(Rec709ToRec2020(lin709), 0.0) * PaperNits;
        return float4(LinearNitsToPQ(nits2020), 1.0);
    }

    // Contrast & OLED black floor
    lin709 = max(lin709 + BlackFloor, 0.0);
    lin709 = pow(lin709, GammaVal);

    // Wide Color Gamut saturation expansion before BT.2020 transform (utilizes DCI-P3 / BT.2020 primaries!)
    float y709 = Luma709(lin709);
    float3 wcg709 = lerp(float3(y709, y709, y709), lin709, Saturation);
    float3 lin2020 = max(Rec709ToRec2020(wcg709), 0.0);

    // Luminance-preserving inverse tone mapping directly in linear nits
    float highlight = saturate(pow(saturate(y709), 2.0) * HighlightBoost);
    float targetNitsScale = lerp(PaperNits, PeakNits, highlight);
    float3 hdrNits = lin2020 * targetNitsScale;

    // Optional smooth wide neon glow (chroma-selective so white HUD text stays 100% crisp)
    if (GlowStrength > 0.001)
    {
        float2 px = float2(TexelX, TexelY);
        float3 g = 0.0;
        // Ring 1 (radius 4 px)
        float2 r1 = px * 4.0;
        g += SampleBright2020(i.uv + float2( r1.x,  0.0)) * 0.09;
        g += SampleBright2020(i.uv + float2(-r1.x,  0.0)) * 0.09;
        g += SampleBright2020(i.uv + float2( 0.0,  r1.y)) * 0.09;
        g += SampleBright2020(i.uv + float2( 0.0, -r1.y)) * 0.09;
        // Ring 2 (radius 9 px, diagonal)
        float2 r2 = px * 6.5;
        g += SampleBright2020(i.uv + float2( r2.x,  r2.y)) * 0.075;
        g += SampleBright2020(i.uv + float2(-r2.x,  r2.y)) * 0.075;
        g += SampleBright2020(i.uv + float2( r2.x, -r2.y)) * 0.075;
        g += SampleBright2020(i.uv + float2(-r2.x, -r2.y)) * 0.075;
        // Ring 3 (radius 15 px, wide soft halo)
        float2 r3 = px * 14.0;
        g += SampleBright2020(i.uv + float2( r3.x,  0.0)) * 0.05;
        g += SampleBright2020(i.uv + float2(-r3.x,  0.0)) * 0.05;
        g += SampleBright2020(i.uv + float2( 0.0,  r3.y)) * 0.05;
        g += SampleBright2020(i.uv + float2( 0.0, -r3.y)) * 0.05;
        float2 r4 = px * 10.5;
        g += SampleBright2020(i.uv + float2( r4.x,  r4.y)) * 0.035;
        g += SampleBright2020(i.uv + float2(-r4.x,  r4.y)) * 0.035;
        g += SampleBright2020(i.uv + float2( r4.x, -r4.y)) * 0.035;
        g += SampleBright2020(i.uv + float2(-r4.x, -r4.y)) * 0.035;
        hdrNits += g * (PeakNits * 0.35 * GlowStrength);
    }

    // Luminance-preserving peak cap to PeakNits (prevents hue shifts on extreme white flashes)
    float outLuma = max(Luma2020(hdrNits), 1e-5);
    if (outLuma > PeakNits)
    {
        hdrNits *= (PeakNits / outLuma);
    }
    hdrNits = min(hdrNits, PeakNits);

    return float4(LinearNitsToPQ(hdrNits), 1.0);
}
"#;

const UI_SHADER_SRC: &str = r#"
Texture2D FontTex : register(t0);
SamplerState PointSamp : register(s0);

cbuffer UiParams : register(b0)
{
    float PaperNits;
    float IsHdr10Pq;
    float _Pad0;
    float _Pad1;
};

struct VSIn
{
    float2 pos : POSITION;
    float2 uv  : TEXCOORD0;
    float4 col : COLOR0;
};

struct VSOut
{
    float4 pos : SV_Position;
    float2 uv  : TEXCOORD0;
    float4 col : COLOR0;
};

VSOut VSMain(VSIn i)
{
    VSOut o;
    o.pos = float4(i.pos, 0.0, 1.0);
    o.uv  = i.uv;
    o.col = i.col;
    return o;
}

float3 SrgbToLinear(float3 c)
{
    float3 lo = c / 12.92;
    float3 hi = pow(max((c + 0.055) / 1.055, 0.0), 2.4);
    return lerp(lo, hi, step(0.04045, c));
}

float3 Rec709ToRec2020(float3 c)
{
    float3 r;
    r.x = 0.6274039 * c.x + 0.3292830 * c.y + 0.0433131 * c.z;
    r.y = 0.0690973 * c.x + 0.9195404 * c.y + 0.0113623 * c.z;
    r.z = 0.0163914 * c.x + 0.0880133 * c.y + 0.8955953 * c.z;
    return r;
}

float3 LinearNitsToPQ(float3 nits)
{
    const float m1 = 0.1593017578125;
    const float m2 = 78.84375;
    const float c1 = 0.8359375;
    const float c2 = 18.8515625;
    const float c3 = 18.6875;
    float3 y = saturate(nits / 10000.0);
    float3 ym1 = pow(y, m1);
    return pow(max((c1 + c2 * ym1) / (1.0 + c3 * ym1), 0.0), m2);
}

float4 PSMain(VSOut i) : SV_Target
{
    float4 tex = FontTex.Sample(PointSamp, i.uv);
    float4 c = i.col * tex;
    if (IsHdr10Pq > 0.5)
    {
        float3 lin709 = SrgbToLinear(saturate(c.rgb));
        float3 nits2020 = max(Rec709ToRec2020(lin709), 0.0) * PaperNits;
        c.rgb = LinearNitsToPQ(nits2020);
    }
    return c;
}
"#;

struct HdrRenderer {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    swapchain: IDXGISwapChain,
    hwnd: HWND,
    swap_w: u32,
    swap_h: u32,
    render_w: u32,
    render_h: u32,
    is_hdr10_pq: bool,
    allow_tearing: bool,
    last_meta_peak: f32,
    last_meta_paper: f32,

    // Rolling FPS meter
    fps_window_start: Instant,
    fps_frames: u32,

    // Proxy backbuffer that FNA3D draws into
    scene_tex: Option<ID3D11Texture2D>,
    scene_srv: Option<ID3D11ShaderResourceView>,

    // Real swapchain backbuffer RTV
    backbuffer_rtv: Option<ID3D11RenderTargetView>,

    // HDR10 PQ pass resources
    hdr_vs: ID3D11VertexShader,
    hdr_ps: ID3D11PixelShader,
    hdr_cb: ID3D11Buffer,
    linear_sampler: ID3D11SamplerState,

    // UI overlay resources
    ui_vs: ID3D11VertexShader,
    ui_ps: ID3D11PixelShader,
    ui_layout: ID3D11InputLayout,
    ui_cb: ID3D11Buffer,
    ui_vb: Option<ID3D11Buffer>,
    ui_vb_cap: usize,
    font_srv: ID3D11ShaderResourceView,
    font_is_ttf: bool,
    point_sampler: ID3D11SamplerState,

    // Common pipeline states
    blend_opaque: ID3D11BlendState,
    blend_alpha: ID3D11BlendState,
    raster_state: ID3D11RasterizerState,
    depth_state: ID3D11DepthStencilState,
}

unsafe impl Send for HdrRenderer {}
unsafe impl Sync for HdrRenderer {}

static RENDERER: Mutex<Option<HdrRenderer>> = Mutex::new(None);

unsafe fn compile_shader(src: &str, entry: &[u8], target: &[u8]) -> Result<ID3DBlob, String> {
    let mut blob: Option<ID3DBlob> = None;
    let mut err: Option<ID3DBlob> = None;
    let res = D3DCompile(
        src.as_ptr() as *const c_void,
        src.len(),
        PCSTR::null(),
        None,
        None,
        PCSTR(entry.as_ptr()),
        PCSTR(target.as_ptr()),
        0,
        0,
        &mut blob,
        Some(&mut err),
    );
    if res.is_err() {
        let msg = if let Some(eb) = err {
            let slice =
                std::slice::from_raw_parts(eb.GetBufferPointer() as *const u8, eb.GetBufferSize());
            String::from_utf8_lossy(slice).into_owned()
        } else {
            format!("HRESULT {:?}", res)
        };
        return Err(msg);
    }
    blob.ok_or_else(|| "Empty shader blob".to_string())
}

unsafe fn detect_monitor_hdr(factory: &IDXGIFactory1, hwnd: HWND) -> (bool, f32) {
    let target_mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    let mut adapter_idx = 0u32;
    let mut fallback = (false, 0.0f32);
    while let Ok(adapter) = factory.EnumAdapters1(adapter_idx) {
        let mut out_idx = 0u32;
        while let Ok(output) = adapter.EnumOutputs(out_idx) {
            if let Ok(out6) = output.cast::<IDXGIOutput6>() {
                if let Ok(desc) = out6.GetDesc1() {
                    let is_hdr = desc.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
                    let max_nits = desc.MaxLuminance;
                    if desc.Monitor == target_mon {
                        return (is_hdr, max_nits);
                    }
                    if is_hdr && !fallback.0 {
                        fallback = (is_hdr, max_nits);
                    }
                }
            }
            out_idx += 1;
        }
        adapter_idx += 1;
    }
    fallback
}

unsafe fn check_tearing_support(factory: &IDXGIFactory1) -> bool {
    if let Ok(f5) = factory.cast::<IDXGIFactory5>() {
        let mut allow: i32 = 0;
        let hr = f5.CheckFeatureSupport(
            DXGI_FEATURE_PRESENT_ALLOW_TEARING,
            &mut allow as *mut i32 as *mut c_void,
            std::mem::size_of::<i32>() as u32,
        );
        return hr.is_ok() && allow != 0;
    }
    false
}

unsafe fn apply_hdr10_metadata(sc: &IDXGISwapChain, peak_nits: f32, paper_nits: f32) {
    if let Ok(sc4) = sc.cast::<IDXGISwapChain4>() {
        // ITU-R BT.2020 primaries & D65 white point (units of 0.00002)
        let meta = DXGI_HDR_METADATA_HDR10 {
            RedPrimary: [35400, 14600],
            GreenPrimary: [8500, 39850],
            BluePrimary: [6550, 2300],
            WhitePoint: [15635, 16450],
            MaxMasteringLuminance: (peak_nits.clamp(200.0, 10000.0) * 10000.0) as u32,
            MinMasteringLuminance: 1, // 0.0001 nits
            MaxContentLightLevel: peak_nits.clamp(200.0, 10000.0) as u16,
            MaxFrameAverageLightLevel: paper_nits.clamp(80.0, 2000.0) as u16,
        };
        let meta_bytes = std::slice::from_raw_parts(
            &meta as *const DXGI_HDR_METADATA_HDR10 as *const u8,
            std::mem::size_of::<DXGI_HDR_METADATA_HDR10>(),
        );
        let _ = sc4.SetHDRMetaData(DXGI_HDR_METADATA_TYPE_HDR10, Some(meta_bytes));
    }
}

pub fn desired_render_size(swap_w: u32, swap_h: u32) -> (u32, u32) {
    let cfg = get_config();
    if cfg.display_mode == DisplayMode::Borderless && cfg.width >= 320 && cfg.height >= 240 {
        (cfg.width as u32, cfg.height as u32)
    } else {
        (swap_w.max(1), swap_h.max(1))
    }
}

pub fn get_active_render_size() -> Option<(i32, i32)> {
    let guard = RENDERER.lock().ok()?;
    let r = guard.as_ref()?;
    Some((r.render_w as i32, r.render_h as i32))
}

impl HdrRenderer {
    unsafe fn new(
        device: ID3D11Device,
        context: ID3D11DeviceContext,
        swapchain: IDXGISwapChain,
        hwnd: HWND,
        swap_w: u32,
        swap_h: u32,
        is_hdr10_pq: bool,
        allow_tearing: bool,
    ) -> Result<Self, String> {
        let hdr_vs_blob = compile_shader(HDR_SHADER_SRC, b"VSMain\0", b"vs_4_0\0")?;
        let hdr_ps_blob = compile_shader(HDR_SHADER_SRC, b"PSMain\0", b"ps_4_0\0")?;
        let ui_vs_blob = compile_shader(UI_SHADER_SRC, b"VSMain\0", b"vs_4_0\0")?;
        let ui_ps_blob = compile_shader(UI_SHADER_SRC, b"PSMain\0", b"ps_4_0\0")?;

        let mut hdr_vs: Option<ID3D11VertexShader> = None;
        device
            .CreateVertexShader(
                std::slice::from_raw_parts(
                    hdr_vs_blob.GetBufferPointer() as *const u8,
                    hdr_vs_blob.GetBufferSize(),
                ),
                None,
                Some(&mut hdr_vs),
            )
            .map_err(|e| format!("CreateVertexShader HDR10: {:?}", e))?;
        let hdr_vs = hdr_vs.unwrap();

        let mut hdr_ps: Option<ID3D11PixelShader> = None;
        device
            .CreatePixelShader(
                std::slice::from_raw_parts(
                    hdr_ps_blob.GetBufferPointer() as *const u8,
                    hdr_ps_blob.GetBufferSize(),
                ),
                None,
                Some(&mut hdr_ps),
            )
            .map_err(|e| format!("CreatePixelShader HDR10: {:?}", e))?;
        let hdr_ps = hdr_ps.unwrap();

        let mut ui_vs: Option<ID3D11VertexShader> = None;
        let ui_vs_bytes = std::slice::from_raw_parts(
            ui_vs_blob.GetBufferPointer() as *const u8,
            ui_vs_blob.GetBufferSize(),
        );
        device
            .CreateVertexShader(ui_vs_bytes, None, Some(&mut ui_vs))
            .map_err(|e| format!("CreateVertexShader UI: {:?}", e))?;
        let ui_vs = ui_vs.unwrap();

        let mut ui_ps: Option<ID3D11PixelShader> = None;
        device
            .CreatePixelShader(
                std::slice::from_raw_parts(
                    ui_ps_blob.GetBufferPointer() as *const u8,
                    ui_ps_blob.GetBufferSize(),
                ),
                None,
                Some(&mut ui_ps),
            )
            .map_err(|e| format!("CreatePixelShader UI: {:?}", e))?;
        let ui_ps = ui_ps.unwrap();

        let layout_elems = [
            D3D11_INPUT_ELEMENT_DESC {
                SemanticName: PCSTR(b"POSITION\0".as_ptr()),
                SemanticIndex: 0,
                Format: DXGI_FORMAT_R32G32_FLOAT,
                InputSlot: 0,
                AlignedByteOffset: 0,
                InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                InstanceDataStepRate: 0,
            },
            D3D11_INPUT_ELEMENT_DESC {
                SemanticName: PCSTR(b"TEXCOORD\0".as_ptr()),
                SemanticIndex: 0,
                Format: DXGI_FORMAT_R32G32_FLOAT,
                InputSlot: 0,
                AlignedByteOffset: 8,
                InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                InstanceDataStepRate: 0,
            },
            D3D11_INPUT_ELEMENT_DESC {
                SemanticName: PCSTR(b"COLOR\0".as_ptr()),
                SemanticIndex: 0,
                Format: DXGI_FORMAT_R32G32B32A32_FLOAT,
                InputSlot: 0,
                AlignedByteOffset: 16,
                InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                InstanceDataStepRate: 0,
            },
        ];
        let mut ui_layout: Option<ID3D11InputLayout> = None;
        device
            .CreateInputLayout(&layout_elems, ui_vs_bytes, Some(&mut ui_layout))
            .map_err(|e| format!("CreateInputLayout UI: {:?}", e))?;
        let ui_layout = ui_layout.unwrap();

        // Constant buffers
        let mut hdr_cb: Option<ID3D11Buffer> = None;
        device
            .CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: std::mem::size_of::<HdrParamsCB>() as u32,
                    Usage: D3D11_USAGE_DYNAMIC,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut hdr_cb),
            )
            .map_err(|e| format!("CreateBuffer hdr_cb: {:?}", e))?;
        let hdr_cb = hdr_cb.unwrap();

        let mut ui_cb: Option<ID3D11Buffer> = None;
        device
            .CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: std::mem::size_of::<UiParamsCB>() as u32,
                    Usage: D3D11_USAGE_DYNAMIC,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut ui_cb),
            )
            .map_err(|e| format!("CreateBuffer ui_cb: {:?}", e))?;
        let ui_cb = ui_cb.unwrap();

        // Samplers
        let mut linear_sampler: Option<ID3D11SamplerState> = None;
        device
            .CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    ComparisonFunc: D3D11_COMPARISON_NEVER,
                    MaxLOD: f32::MAX,
                    ..Default::default()
                },
                Some(&mut linear_sampler),
            )
            .map_err(|e| format!("CreateSamplerState linear: {:?}", e))?;
        let linear_sampler = linear_sampler.unwrap();

        let mut point_sampler: Option<ID3D11SamplerState> = None;
        device
            .CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_POINT,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    ComparisonFunc: D3D11_COMPARISON_NEVER,
                    MaxLOD: f32::MAX,
                    ..Default::default()
                },
                Some(&mut point_sampler),
            )
            .map_err(|e| format!("CreateSamplerState point: {:?}", e))?;
        let point_sampler = point_sampler.unwrap();

        // Native Super Hexagon TrueType font atlas (bumpitup.ttf @ 96px, fallback 8x8)
        let atlas = get_font_atlas();
        let mut font_tex: Option<ID3D11Texture2D> = None;
        device
            .CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: atlas.width as u32,
                    Height: atlas.height as u32,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_IMMUTABLE,
                    BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                    ..Default::default()
                },
                Some(&D3D11_SUBRESOURCE_DATA {
                    pSysMem: atlas.rgba.as_ptr() as *const c_void,
                    SysMemPitch: (atlas.width * 4) as u32,
                    SysMemSlicePitch: 0,
                }),
                Some(&mut font_tex),
            )
            .map_err(|e| format!("CreateTexture2D font: {:?}", e))?;
        let font_tex = font_tex.unwrap();
        let font_is_ttf = atlas.is_ttf;

        let mut font_srv: Option<ID3D11ShaderResourceView> = None;
        device
            .CreateShaderResourceView(&font_tex, None, Some(&mut font_srv))
            .map_err(|e| format!("CreateSRV font: {:?}", e))?;
        let font_srv = font_srv.unwrap();

        // Blend states
        let mut blend_opaque_desc = D3D11_BLEND_DESC::default();
        blend_opaque_desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
            BlendEnable: false.into(),
            RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            ..Default::default()
        };
        let mut blend_opaque: Option<ID3D11BlendState> = None;
        device
            .CreateBlendState(&blend_opaque_desc, Some(&mut blend_opaque))
            .map_err(|e| format!("CreateBlendState opaque: {:?}", e))?;
        let blend_opaque = blend_opaque.unwrap();

        let mut blend_alpha_desc = D3D11_BLEND_DESC::default();
        blend_alpha_desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
            BlendEnable: true.into(),
            SrcBlend: D3D11_BLEND_SRC_ALPHA,
            DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOp: D3D11_BLEND_OP_ADD,
            SrcBlendAlpha: D3D11_BLEND_ONE,
            DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOpAlpha: D3D11_BLEND_OP_ADD,
            RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
        };
        let mut blend_alpha: Option<ID3D11BlendState> = None;
        device
            .CreateBlendState(&blend_alpha_desc, Some(&mut blend_alpha))
            .map_err(|e| format!("CreateBlendState alpha: {:?}", e))?;
        let blend_alpha = blend_alpha.unwrap();

        let mut raster_state: Option<ID3D11RasterizerState> = None;
        device
            .CreateRasterizerState(
                &D3D11_RASTERIZER_DESC {
                    FillMode: D3D11_FILL_SOLID,
                    CullMode: D3D11_CULL_NONE,
                    DepthClipEnable: false.into(),
                    ..Default::default()
                },
                Some(&mut raster_state),
            )
            .map_err(|e| format!("CreateRasterizerState: {:?}", e))?;
        let raster_state = raster_state.unwrap();

        let mut depth_state: Option<ID3D11DepthStencilState> = None;
        device
            .CreateDepthStencilState(
                &D3D11_DEPTH_STENCIL_DESC {
                    DepthEnable: false.into(),
                    StencilEnable: false.into(),
                    ..Default::default()
                },
                Some(&mut depth_state),
            )
            .map_err(|e| format!("CreateDepthStencilState: {:?}", e))?;
        let depth_state = depth_state.unwrap();

        let (render_w, render_h) = desired_render_size(swap_w, swap_h);

        let mut r = Self {
            device,
            context,
            swapchain,
            hwnd,
            swap_w: swap_w.max(1),
            swap_h: swap_h.max(1),
            render_w,
            render_h,
            is_hdr10_pq,
            allow_tearing,
            last_meta_peak: 0.0,
            last_meta_paper: 0.0,
            fps_window_start: Instant::now(),
            fps_frames: 0,
            scene_tex: None,
            scene_srv: None,
            backbuffer_rtv: None,
            hdr_vs,
            hdr_ps,
            hdr_cb,
            linear_sampler,
            ui_vs,
            ui_ps,
            ui_layout,
            ui_cb,
            ui_vb: None,
            ui_vb_cap: 0,
            font_srv,
            font_is_ttf,
            point_sampler,
            blend_opaque,
            blend_alpha,
            raster_state,
            depth_state,
        };
        r.create_targets()?;
        Ok(r)
    }

    unsafe fn release_targets(&mut self) {
        self.backbuffer_rtv = None;
        self.scene_srv = None;
        self.scene_tex = None;
    }

    unsafe fn create_targets(&mut self) -> Result<(), String> {
        // Real swapchain backbuffer (via original GetBuffer!)
        let orig_get_buf: FnGetBuffer =
            std::mem::transmute(ORIG_GET_BUFFER.load(Ordering::SeqCst));
        let mut raw_bb: *mut c_void = ptr::null_mut();
        let hr = orig_get_buf(
            self.swapchain.as_raw(),
            0,
            &ID3D11Texture2D::IID,
            &mut raw_bb,
        );
        if hr.is_err() || raw_bb.is_null() {
            return Err(format!("orig GetBuffer(0) failed: {:?}", hr));
        }
        let bb_tex = ID3D11Texture2D::from_raw(raw_bb);
        let mut bb_desc = D3D11_TEXTURE2D_DESC::default();
        bb_tex.GetDesc(&mut bb_desc);
        self.swap_w = bb_desc.Width.max(1);
        self.swap_h = bb_desc.Height.max(1);

        let mut bb_rtv: Option<ID3D11RenderTargetView> = None;
        self.device
            .CreateRenderTargetView(&bb_tex, None, Some(&mut bb_rtv))
            .map_err(|e| format!("CreateRenderTargetView bb: {:?}", e))?;
        self.backbuffer_rtv = bb_rtv;

        // Intermediate sceneTex at desired render resolution (FNA3D renders here)
        let (rw, rh) = desired_render_size(self.swap_w, self.swap_h);
        self.render_w = rw;
        self.render_h = rh;

        let mut scene_tex: Option<ID3D11Texture2D> = None;
        self.device
            .CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: self.render_w,
                    Height: self.render_h,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                    ..Default::default()
                },
                None,
                Some(&mut scene_tex),
            )
            .map_err(|e| format!("CreateTexture2D scene: {:?}", e))?;
        let scene_tex = scene_tex.unwrap();

        let mut srv_desc = D3D11_SHADER_RESOURCE_VIEW_DESC::default();
        srv_desc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
        srv_desc.ViewDimension = windows::Win32::Graphics::Direct3D::D3D11_SRV_DIMENSION_TEXTURE2D;
        srv_desc.Anonymous.Texture2D.MipLevels = 1;
        let mut scene_srv: Option<ID3D11ShaderResourceView> = None;
        self.device
            .CreateShaderResourceView(&scene_tex, Some(&srv_desc), Some(&mut scene_srv))
            .map_err(|e| format!("CreateSRV scene: {:?}", e))?;

        self.scene_tex = Some(scene_tex);
        self.scene_srv = scene_srv;

        update_config(|c| {
            c.current_width = self.render_w as i32;
            c.current_height = self.render_h as i32;
            c.active_swapchain_hdr = self.is_hdr10_pq;
        });

        log_line(&format!(
            "Targets ready: swap={}x{}, render={}x{}, HDR10_PQ={}",
            self.swap_w, self.swap_h, self.render_w, self.render_h, self.is_hdr10_pq
        ));
        Ok(())
    }

    unsafe fn render_hdr_and_overlay(&mut self) {
        let Some(bb_rtv) = self.backbuffer_rtv.clone() else {
            return;
        };
        let Some(scene_srv) = self.scene_srv.clone() else {
            return;
        };

        // Measure actual presented FPS over 0.35s windows
        self.fps_frames += 1;
        let elapsed = self.fps_window_start.elapsed().as_secs_f32();
        if elapsed >= 0.35 {
            let fps = self.fps_frames as f32 / elapsed;
            self.fps_frames = 0;
            self.fps_window_start = Instant::now();
            update_config(|c| c.measured_fps = fps);
            static LOGGED_COUNT: AtomicUsize = AtomicUsize::new(0);
            let n = LOGGED_COUNT.fetch_add(1, Ordering::SeqCst);
            if n == 2 {
                log_line(&format!("Measured steady-state frame rate: {:.1} FPS", fps));
            }
        }

        let cfg = get_config();

        let eff_peak_nits = if cfg.hdr_peak_nits > 0.0 {
            cfg.hdr_peak_nits
        } else if cfg.detected_max_nits >= 200.0 {
            cfg.detected_max_nits
        } else {
            800.0
        };
        let eff_paper_nits = cfg.hdr_paper_white_nits.clamp(80.0, eff_peak_nits);

        if self.is_hdr10_pq
            && ((eff_peak_nits - self.last_meta_peak).abs() > 1.0
                || (eff_paper_nits - self.last_meta_paper).abs() > 1.0)
        {
            apply_hdr10_metadata(&self.swapchain, eff_peak_nits, eff_paper_nits);
            self.last_meta_peak = eff_peak_nits;
            self.last_meta_paper = eff_paper_nits;
        }

        // --- Save D3D11 immediate context state ---
        let mut saved_rtv: [Option<ID3D11RenderTargetView>; 1] = [None];
        let mut saved_dsv = None;
        self.context
            .OMGetRenderTargets(Some(&mut saved_rtv), Some(&mut saved_dsv));

        let mut vp_count = 4u32;
        let mut saved_vps = [D3D11_VIEWPORT::default(); 4];
        self.context
            .RSGetViewports(&mut vp_count, Some(saved_vps.as_mut_ptr()));

        let mut saved_vs = None;
        self.context.VSGetShader(&mut saved_vs, None, None);
        let mut saved_ps = None;
        self.context.PSGetShader(&mut saved_ps, None, None);

        let mut saved_ps_srv: [Option<ID3D11ShaderResourceView>; 1] = [None];
        self.context.PSGetShaderResources(0, Some(&mut saved_ps_srv));
        let mut saved_ps_samp: [Option<ID3D11SamplerState>; 1] = [None];
        self.context.PSGetSamplers(0, Some(&mut saved_ps_samp));
        let mut saved_ps_cb: [Option<ID3D11Buffer>; 1] = [None];
        self.context.PSGetConstantBuffers(0, Some(&mut saved_ps_cb));

        let mut saved_blend = None;
        let mut saved_blend_factor = [0.0f32; 4];
        let mut saved_sample_mask = 0u32;
        self.context.OMGetBlendState(
            Some(&mut saved_blend),
            Some(&mut saved_blend_factor),
            Some(&mut saved_sample_mask),
        );
        let saved_rs = self.context.RSGetState().ok();
        let mut saved_ds = None;
        let mut saved_stencil_ref = 0u32;
        self.context
            .OMGetDepthStencilState(Some(&mut saved_ds), Some(&mut saved_stencil_ref));

        let saved_layout = self.context.IAGetInputLayout().ok();
        let saved_topo: D3D_PRIMITIVE_TOPOLOGY = self.context.IAGetPrimitiveTopology();
        let mut saved_vb: [Option<ID3D11Buffer>; 1] = [None];
        let mut saved_stride = [0u32; 1];
        let mut saved_offset = [0u32; 1];
        self.context.IAGetVertexBuffers(
            0,
            1,
            Some(saved_vb.as_mut_ptr()),
            Some(saved_stride.as_mut_ptr()),
            Some(saved_offset.as_mut_ptr()),
        );

        // --- Pass 1: HDR10 PQ / Scaling Pass onto real swapchain backbuffer ---
        let null_rtv: [Option<ID3D11RenderTargetView>; 1] = [None];
        self.context.OMSetRenderTargets(Some(&null_rtv), None);
        let rtvs = [Some(bb_rtv.clone())];
        self.context.OMSetRenderTargets(Some(&rtvs), None);

        let sw = self.swap_w as f32;
        let sh = self.swap_h as f32;
        let rw = self.render_w as f32;
        let rh = self.render_h as f32;
        let (vp_x, vp_y, vp_w, vp_h) = if self.render_w == self.swap_w && self.render_h == self.swap_h {
            (0.0, 0.0, sw, sh)
        } else {
            let s_asp = sw / sh;
            let r_asp = rw / rh;
            if (s_asp - r_asp).abs() < 0.005 {
                (0.0, 0.0, sw, sh)
            } else if r_asp > s_asp {
                let dh = sw / r_asp;
                (0.0, (sh - dh) * 0.5, sw, dh)
            } else {
                let dw = sh * r_asp;
                ((sw - dw) * 0.5, 0.0, dw, sh)
            }
        };

        if vp_x > 0.5 || vp_y > 0.5 {
            self.context
                .ClearRenderTargetView(&bb_rtv, &[0.0, 0.0, 0.0, 1.0]);
        }

        let vp = D3D11_VIEWPORT {
            TopLeftX: vp_x,
            TopLeftY: vp_y,
            Width: vp_w,
            Height: vp_h,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };
        self.context.RSSetViewports(Some(&[vp]));
        self.context.RSSetState(&self.raster_state);
        self.context.OMSetDepthStencilState(&self.depth_state, 0);
        self.context
            .OMSetBlendState(&self.blend_opaque, Some(&[0.0; 4]), 0xFFFF_FFFF);

        let hdr_mode = if !self.is_hdr10_pq {
            0.0 // SDR passthrough
        } else if cfg.hdr_enabled {
            2.0 // Full HDR10 PQ (BT.2020 + ST.2084)
        } else {
            1.0 // HDR10 PQ SDR reference bypass
        };
        let cb_data = HdrParamsCB {
            paper_nits: eff_paper_nits,
            peak_nits: eff_peak_nits.max(eff_paper_nits),
            highlight_boost: cfg.hdr_highlight_boost,
            saturation: cfg.hdr_saturation,
            gamma: cfg.hdr_gamma,
            glow_strength: cfg.hdr_glow,
            black_floor: cfg.hdr_black_floor,
            hdr_mode,
            texel_x: 1.0 / rw,
            texel_y: 1.0 / rh,
            _pad0: 0.0,
            _pad1: 0.0,
        };
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        if self
            .context
            .Map(&self.hdr_cb, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))
            .is_ok()
        {
            ptr::copy_nonoverlapping(&cb_data, mapped.pData as *mut HdrParamsCB, 1);
            self.context.Unmap(&self.hdr_cb, 0);
        }

        self.context.IASetInputLayout(None);
        self.context
            .IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        self.context.VSSetShader(&self.hdr_vs, None);
        self.context.PSSetShader(&self.hdr_ps, None);
        self.context
            .PSSetConstantBuffers(0, Some(&[Some(self.hdr_cb.clone())]));
        self.context
            .PSSetShaderResources(0, Some(&[Some(scene_srv)]));
        self.context
            .PSSetSamplers(0, Some(&[Some(self.linear_sampler.clone())]));
        self.context.Draw(3, 0);

        // Unbind scene_srv immediately so FNA3D can render to scene_tex next frame without hazard
        let null_srv: [Option<ID3D11ShaderResourceView>; 1] = [None];
        self.context.PSSetShaderResources(0, Some(&null_srv));

        // --- Pass 2: Native Super Hexagon Main Menu Badge, Settings UI & FPS Counter ---
        let on_main = is_on_main_menu();
        let ui_verts = build_overlay_vertices(sw, sh, &cfg, on_main);
        if !ui_verts.is_empty() {
            if self.ui_vb.is_none() || self.ui_vb_cap < ui_verts.len() {
                let cap = ui_verts.len().next_power_of_two().max(4096);
                let mut vb: Option<ID3D11Buffer> = None;
                if self
                    .device
                    .CreateBuffer(
                        &D3D11_BUFFER_DESC {
                            ByteWidth: (cap * std::mem::size_of::<UiVertex>()) as u32,
                            Usage: D3D11_USAGE_DYNAMIC,
                            BindFlags: D3D11_BIND_VERTEX_BUFFER.0 as u32,
                            CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                            ..Default::default()
                        },
                        None,
                        Some(&mut vb),
                    )
                    .is_ok()
                {
                    self.ui_vb = vb;
                    self.ui_vb_cap = cap;
                }
            }

            if let Some(vb) = self.ui_vb.clone() {
                let mut vb_map = D3D11_MAPPED_SUBRESOURCE::default();
                if self
                    .context
                    .Map(&vb, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut vb_map))
                    .is_ok()
                {
                    ptr::copy_nonoverlapping(
                        ui_verts.as_ptr(),
                        vb_map.pData as *mut UiVertex,
                        ui_verts.len(),
                    );
                    self.context.Unmap(&vb, 0);

                    let ui_cb_data = UiParamsCB {
                        paper_nits: eff_paper_nits,
                        is_hdr10_pq: if self.is_hdr10_pq { 1.0 } else { 0.0 },
                        _pad0: 0.0,
                        _pad1: 0.0,
                    };
                    let mut cb_map = D3D11_MAPPED_SUBRESOURCE::default();
                    if self
                        .context
                        .Map(&self.ui_cb, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut cb_map))
                        .is_ok()
                    {
                        ptr::copy_nonoverlapping(
                            &ui_cb_data,
                            cb_map.pData as *mut UiParamsCB,
                            1,
                        );
                        self.context.Unmap(&self.ui_cb, 0);
                    }

                    let full_vp = D3D11_VIEWPORT {
                        TopLeftX: 0.0,
                        TopLeftY: 0.0,
                        Width: sw,
                        Height: sh,
                        MinDepth: 0.0,
                        MaxDepth: 1.0,
                    };
                    self.context.RSSetViewports(Some(&[full_vp]));
                    self.context.OMSetBlendState(
                        &self.blend_alpha,
                        Some(&[0.0; 4]),
                        0xFFFF_FFFF,
                    );
                    self.context.IASetInputLayout(&self.ui_layout);
                    let stride = std::mem::size_of::<UiVertex>() as u32;
                    let offset = 0u32;
                    self.context.IASetVertexBuffers(
                        0,
                        1,
                        Some(&Some(vb)),
                        Some(&stride),
                        Some(&offset),
                    );
                    self.context.VSSetShader(&self.ui_vs, None);
                    self.context.PSSetShader(&self.ui_ps, None);
                    self.context
                        .PSSetConstantBuffers(0, Some(&[Some(self.ui_cb.clone())]));
                    self.context
                        .PSSetShaderResources(0, Some(&[Some(self.font_srv.clone())]));
                    let ui_samp = if self.font_is_ttf {
                        self.linear_sampler.clone()
                    } else {
                        self.point_sampler.clone()
                    };
                    self.context.PSSetSamplers(0, Some(&[Some(ui_samp)]));
                    self.context.Draw(ui_verts.len() as u32, 0);
                }
            }
        }

        // --- Restore D3D11 immediate context state ---
        self.context.PSSetShaderResources(0, Some(&saved_ps_srv));
        self.context.PSSetSamplers(0, Some(&saved_ps_samp));
        self.context.PSSetConstantBuffers(0, Some(&saved_ps_cb));
        self.context.VSSetShader(saved_vs.as_ref(), None);
        self.context.PSSetShader(saved_ps.as_ref(), None);
        self.context.IASetInputLayout(saved_layout.as_ref());
        self.context.IASetPrimitiveTopology(saved_topo);
        self.context.IASetVertexBuffers(
            0,
            1,
            Some(saved_vb.as_ptr()),
            Some(saved_stride.as_ptr()),
            Some(saved_offset.as_ptr()),
        );
        self.context.OMSetBlendState(
            saved_blend.as_ref(),
            Some(&saved_blend_factor),
            saved_sample_mask,
        );
        self.context.RSSetState(saved_rs.as_ref());
        self.context
            .OMSetDepthStencilState(saved_ds.as_ref(), saved_stencil_ref);
        if vp_count > 0 {
            self.context
                .RSSetViewports(Some(&saved_vps[..(vp_count as usize).min(4)]));
        }
        self.context
            .OMSetRenderTargets(Some(&saved_rtv), saved_dsv.as_ref());
    }
}

unsafe fn patch_vtable_slot(obj: *mut c_void, slot: usize, hook_fn: usize) -> usize {
    let vtbl = *(obj as *const *mut usize);
    let entry = vtbl.add(slot);
    let mut old_prot = PAGE_PROTECTION_FLAGS(0);
    if VirtualProtect(entry as *const c_void, 4, PAGE_READWRITE, &mut old_prot).is_ok() {
        let orig = *entry;
        *entry = hook_fn;
        let _ = VirtualProtect(entry as *const c_void, 4, old_prot, &mut old_prot);
        orig
    } else {
        0
    }
}

pub unsafe extern "system" fn hooked_create_dxgi_factory1(
    riid: *const GUID,
    pp_factory: *mut *mut c_void,
) -> HRESULT {
    let orig_ptr = ORIG_CREATE_DXGI_FACTORY1.load(Ordering::SeqCst);
    if orig_ptr == 0 {
        return HRESULT(-1);
    }
    let orig: FnCreateDxgiFactory1 = std::mem::transmute(orig_ptr);
    let hr = orig(riid, pp_factory);
    if hr.is_ok() && !pp_factory.is_null() && !(*pp_factory).is_null() {
        if !FACTORY_HOOKED.swap(true, Ordering::SeqCst) {
            let orig_cs =
                patch_vtable_slot(*pp_factory, 10, hooked_create_swap_chain as *const () as usize);
            ORIG_CREATE_SWAP_CHAIN.store(orig_cs, Ordering::SeqCst);
            log_line(&format!(
                "Hooked IDXGIFactory::CreateSwapChain (orig=0x{:08X})",
                orig_cs
            ));
        }
    }
    hr
}

unsafe extern "system" fn hooked_create_swap_chain(
    factory_raw: *mut c_void,
    device_raw: *mut c_void,
    desc_ptr: *mut DXGI_SWAP_CHAIN_DESC,
    pp_swapchain: *mut *mut c_void,
) -> HRESULT {
    let orig: FnCreateSwapChain = std::mem::transmute(ORIG_CREATE_SWAP_CHAIN.load(Ordering::SeqCst));
    if desc_ptr.is_null() || device_raw.is_null() || pp_swapchain.is_null() {
        return orig(factory_raw, device_raw, desc_ptr, pp_swapchain);
    }

    let orig_desc = *desc_ptr;
    let hwnd = orig_desc.OutputWindow;
    if !hwnd.0.is_null() {
        GAME_HWND.store(hwnd.0 as usize, Ordering::SeqCst);
    }

    let factory_ref = IDXGIFactory1::from_raw_borrowed(&factory_raw);
    let (win_hdr, max_nits, allow_tearing) = if let Some(f) = factory_ref {
        let (h, n) = detect_monitor_hdr(f, hwnd);
        let t = check_tearing_support(f);
        (h, n, t)
    } else {
        (false, 0.0, false)
    };

    let cfg = update_config(|c| {
        c.windows_hdr_active = win_hdr;
        c.detected_max_nits = max_nits;
    });

    log_line(&format!(
        "CreateSwapChain requested: {}x{}, fmt={:?}, WindowsHDR={}, MaxNits={:.0}, Tearing={}",
        orig_desc.BufferDesc.Width,
        orig_desc.BufferDesc.Height,
        orig_desc.BufferDesc.Format,
        win_hdr,
        max_nits,
        allow_tearing
    ));

    let mut rc = RECT::default();
    let (swap_w, swap_h) = if GetClientRect(hwnd, &mut rc).is_ok()
        && (rc.right - rc.left) > 0
        && (rc.bottom - rc.top) > 0
    {
        ((rc.right - rc.left) as u32, (rc.bottom - rc.top) as u32)
    } else {
        (
            orig_desc.BufferDesc.Width.max(1),
            orig_desc.BufferDesc.Height.max(1),
        )
    };

    // Native HDR10 PQ: DXGI_FORMAT_R10G10B10A2_UNORM + DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020
    let want_hdr10 = win_hdr || cfg.force_hdr;
    let mut mod_desc = orig_desc;
    mod_desc.BufferDesc.Width = swap_w;
    mod_desc.BufferDesc.Height = swap_h;
    mod_desc.BufferDesc.Format = if want_hdr10 {
        DXGI_FORMAT_R10G10B10A2_UNORM
    } else {
        DXGI_FORMAT_R8G8B8A8_UNORM
    };
    mod_desc.SampleDesc = DXGI_SAMPLE_DESC { Count: 1, Quality: 0 };
    mod_desc.BufferCount = orig_desc.BufferCount.max(3);
    mod_desc.SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD;
    mod_desc.Windowed = true.into();
    if allow_tearing {
        mod_desc.Flags |= DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING.0 as u32;
    }

    let mut is_hdr10_pq = want_hdr10;
    let mut used_tearing = allow_tearing;
    let mut hr = orig(factory_raw, device_raw, &mut mod_desc, pp_swapchain);

    if hr.is_err() {
        log_line(&format!(
            "HDR10 R10G10B10A2 CreateSwapChain failed (0x{:08X}), falling back to SDR FLIP_DISCARD",
            hr.0
        ));
        is_hdr10_pq = false;
        mod_desc.BufferDesc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
        mod_desc.Flags = orig_desc.Flags;
        used_tearing = false;
        hr = orig(factory_raw, device_raw, &mut mod_desc, pp_swapchain);
    }

    if hr.is_err() {
        log_line(&format!(
            "FLIP_DISCARD failed (0x{:08X}), falling back to vanilla CreateSwapChain",
            hr.0
        ));
        let mut fallback_desc = orig_desc;
        hr = orig(factory_raw, device_raw, &mut fallback_desc, pp_swapchain);
        if hr.is_err() {
            return hr;
        }
    }

    let sc_raw = *pp_swapchain;
    if sc_raw.is_null() {
        return hr;
    }

    if !SWAPCHAIN_HOOKED.swap(true, Ordering::SeqCst) {
        let orig_present = patch_vtable_slot(sc_raw, 8, hooked_present as *const () as usize);
        let orig_get_buf = patch_vtable_slot(sc_raw, 9, hooked_get_buffer as *const () as usize);
        let orig_resize =
            patch_vtable_slot(sc_raw, 13, hooked_resize_buffers as *const () as usize);
        ORIG_PRESENT.store(orig_present, Ordering::SeqCst);
        ORIG_GET_BUFFER.store(orig_get_buf, Ordering::SeqCst);
        ORIG_RESIZE_BUFFERS.store(orig_resize, Ordering::SeqCst);
        log_line("Hooked IDXGISwapChain Present / GetBuffer / ResizeBuffers");
    }

    // Set HDR10 PQ color space (ST.2084 + Rec.2020) and HDR10 mastering metadata
    if let Some(sc_ref) = IDXGISwapChain::from_raw_borrowed(&sc_raw) {
        if is_hdr10_pq {
            if let Ok(sc3) = sc_ref.cast::<IDXGISwapChain3>() {
                let mut support = 0u32;
                if sc3
                    .CheckColorSpaceSupport(DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020)
                    .map(|s| support = s)
                    .is_ok()
                    && (support & DXGI_SWAP_CHAIN_COLOR_SPACE_SUPPORT_FLAG_PRESENT.0 as u32) != 0
                {
                    if sc3
                        .SetColorSpace1(DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020)
                        .is_ok()
                    {
                        let peak = if cfg.hdr_peak_nits > 0.0 {
                            cfg.hdr_peak_nits
                        } else if max_nits >= 200.0 {
                            max_nits
                        } else {
                            800.0
                        };
                        apply_hdr10_metadata(sc_ref, peak, cfg.hdr_paper_white_nits);
                        log_line("SetColorSpace1(DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020) HDR10 PQ ACTIVE!");
                    } else {
                        log_line("SetColorSpace1(HDR10 PQ) failed, disabling HDR10 flag");
                        is_hdr10_pq = false;
                    }
                } else {
                    log_line("HDR10 PQ color space unsupported by swapchain");
                    is_hdr10_pq = false;
                }
            } else {
                is_hdr10_pq = false;
            }
        }

        if let Some(dev_unk) = windows::core::IUnknown::from_raw_borrowed(&device_raw) {
            if let Ok(device) = dev_unk.cast::<ID3D11Device>() {
                reflex::init_for_device(&device, cfg.reflex_mode);
                if let Ok(context) = device.GetImmediateContext() {
                    let sc_owned: IDXGISwapChain = sc_ref.clone();
                    match HdrRenderer::new(
                        device,
                        context,
                        sc_owned,
                        hwnd,
                        swap_w,
                        swap_h,
                        is_hdr10_pq,
                        used_tearing,
                    ) {
                        Ok(r) => {
                            if let Ok(mut guard) = RENDERER.lock() {
                                *guard = Some(r);
                            }
                            log_line("HdrRenderer (HDR10 PQ) initialized successfully!");
                        }
                        Err(e) => {
                            log_line(&format!("HdrRenderer init failed: {}", e));
                        }
                    }
                }
            }
        }
    }

    hr
}

unsafe extern "system" fn hooked_get_buffer(
    sc_raw: *mut c_void,
    buffer: u32,
    riid: *const GUID,
    pp_surface: *mut *mut c_void,
) -> HRESULT {
    if buffer == 0 && !riid.is_null() && *riid == ID3D11Texture2D::IID && !pp_surface.is_null() {
        if let Ok(guard) = RENDERER.lock() {
            if let Some(r) = guard.as_ref() {
                if r.swapchain.as_raw() == sc_raw {
                    if let Some(tex) = r.scene_tex.as_ref() {
                        *pp_surface = tex.clone().into_raw();
                        return HRESULT(0);
                    }
                }
            }
        }
    }
    let orig: FnGetBuffer = std::mem::transmute(ORIG_GET_BUFFER.load(Ordering::SeqCst));
    orig(sc_raw, buffer, riid, pp_surface)
}

unsafe extern "system" fn hooked_resize_buffers(
    sc_raw: *mut c_void,
    buffer_count: u32,
    width: u32,
    height: u32,
    new_format: DXGI_FORMAT,
    swapchain_flags: u32,
) -> HRESULT {
    let orig: FnResizeBuffers = std::mem::transmute(ORIG_RESIZE_BUFFERS.load(Ordering::SeqCst));
    let mut is_our_sc = false;
    let mut is_hdr10_pq = false;
    let mut allow_tearing = false;
    let mut actual_w = width;
    let mut actual_h = height;

    if let Ok(mut guard) = RENDERER.lock() {
        if let Some(r) = guard.as_mut() {
            if r.swapchain.as_raw() == sc_raw {
                is_our_sc = true;
                is_hdr10_pq = r.is_hdr10_pq;
                allow_tearing = r.allow_tearing;
                r.context.OMSetRenderTargets(None, None);
                r.release_targets();
                r.context.Flush();

                let mut rc = RECT::default();
                if GetClientRect(r.hwnd, &mut rc).is_ok()
                    && (rc.right - rc.left) > 0
                    && (rc.bottom - rc.top) > 0
                {
                    actual_w = (rc.right - rc.left) as u32;
                    actual_h = (rc.bottom - rc.top) as u32;
                }
            }
        }
    }

    let fmt = if is_our_sc {
        if is_hdr10_pq {
            DXGI_FORMAT_R10G10B10A2_UNORM
        } else {
            DXGI_FORMAT_R8G8B8A8_UNORM
        }
    } else {
        new_format
    };
    let flags = if is_our_sc && allow_tearing {
        swapchain_flags | DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING.0 as u32
    } else {
        swapchain_flags
    };
    let count = if is_our_sc {
        buffer_count.max(3)
    } else {
        buffer_count
    };

    let hr = orig(sc_raw, count, actual_w, actual_h, fmt, flags);
    if hr.is_ok() && is_our_sc {
        if is_hdr10_pq {
            if let Some(sc_ref) = IDXGISwapChain::from_raw_borrowed(&sc_raw) {
                if let Ok(sc3) = sc_ref.cast::<IDXGISwapChain3>() {
                    let _ = sc3.SetColorSpace1(DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020);
                }
            }
        }
        if let Ok(mut guard) = RENDERER.lock() {
            if let Some(r) = guard.as_mut() {
                r.last_meta_peak = 0.0; // force re-send HDR10 metadata on next frame
                if let Err(e) = r.create_targets() {
                    log_line(&format!("create_targets after ResizeBuffers failed: {}", e));
                }
            }
        }
    } else if hr.is_err() {
        log_line(&format!("ResizeBuffers failed: 0x{:08X}", hr.0));
    }
    hr
}

unsafe extern "system" fn hooked_present(
    sc_raw: *mut c_void,
    sync_interval: u32,
    flags: u32,
) -> HRESULT {
    let mut use_tearing = false;
    let reflex_mode = get_config().reflex_mode;
    let fid = reflex::current_frame_id();
    let mut is_our_sc = false;

    if let Ok(mut guard) = RENDERER.lock() {
        if let Some(r) = guard.as_mut() {
            if r.swapchain.as_raw() == sc_raw {
                is_our_sc = true;
                reflex::set_marker(fid, MARKER_RENDERSUBMIT_START, reflex_mode);
                r.render_hdr_and_overlay();
                reflex::set_marker(fid, MARKER_RENDERSUBMIT_END, reflex_mode);
                use_tearing = r.allow_tearing && sync_interval == 0;
            }
        }
    }
    let orig: FnPresent = std::mem::transmute(ORIG_PRESENT.load(Ordering::SeqCst));
    let mut final_flags = flags;
    if use_tearing {
        final_flags |= DXGI_PRESENT_ALLOW_TEARING.0;
    }
    if is_our_sc {
        reflex::set_marker(fid, MARKER_PRESENT_START, reflex_mode);
    }
    let hr = orig(sc_raw, sync_interval, final_flags);
    if is_our_sc {
        reflex::set_marker(fid, MARKER_PRESENT_END, reflex_mode);
        reflex::reset_frame_sim_gate();
        // Pace the start of the NEXT frame exactly once per Present() via NVIDIA Reflex Sleep!
        reflex::sleep_if_enabled(reflex_mode);
    }
    hr
}

#[allow(dead_code)]
pub fn unused_hmodule(_: HMODULE) {}

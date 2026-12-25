//! Direct2D/DirectWrite drawing on DirectComposition swap chains.

mod bitmap;
mod device;
mod fence;
mod offscreen;
mod paths;
mod shapes;
mod surface;
mod text;

use std::collections::HashMap;

use orbit_core::{Col, R};
use windows::Win32::Foundation::D2DERR_RECREATE_TARGET;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;

pub use bitmap::Image;
use fence::Fence;
pub use offscreen::Offscreen;
pub use surface::Surface;
pub use text::{Align, Font};
use text::Text;

/// Decoded image: premultiplied BGRA, top-down.
pub struct Pixels {
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}

pub struct Gfx {
    d3d: ID3D11Device,
    dcomp: IDCompositionDevice,
    dxgi: IDXGIFactory2,
    pub dc: ID2D1DeviceContext,
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    brush: ID2D1SolidColorBrush,
    formats: [IDWriteTextFormat; 5],
    texts: [HashMap<Box<str>, Text>; 5],
    arcs: HashMap<(i32, i32), ID2D1PathGeometry>,
    glow: Option<(Col, ID2D1RadialGradientBrush)>,
    round_caps: ID2D1StrokeStyle,
    frame: u64,
    done: Option<Fence>,
}

const FORMAT: D2D1_PIXEL_FORMAT =
    D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };

fn rect(r: &R) -> D2D_RECT_F {
    D2D_RECT_F { left: r.x as f32, top: r.y as f32, right: r.right() as f32, bottom: r.bottom() as f32 }
}

fn pt(x: f64, y: f64) -> D2D_POINT_2F {
    D2D_POINT_2F { x: x as f32, y: y as f32 }
}

fn col(c: Col) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: c[0], g: c[1], b: c[2], a: c[3] }
}

/// True when the GPU device is gone and everything must be recreated.
pub fn device_lost(e: &windows::core::Error) -> bool {
    [DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, D2DERR_RECREATE_TARGET].contains(&e.code())
}

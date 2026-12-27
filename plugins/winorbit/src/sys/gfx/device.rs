//! Creating the GPU device, factories, text formats and shared brushes.

use std::collections::HashMap;

use windows::core::{w, Interface, Result, PCWSTR};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::*;

use super::text::BASE;
use super::{col, Fence, Gfx};

impl Gfx {
    pub fn new() -> Result<Gfx> {
        unsafe {
            let mut d3d = None;
            let mut create = |driver| {
                D3D11CreateDevice(
                    None,
                    driver,
                    None,
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut d3d),
                    None,
                    None,
                )
            };
            create(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| create(D3D_DRIVER_TYPE_WARP))?;
            let d3d: ID3D11Device = d3d.expect("device is set on success");
            let dev: IDXGIDevice = d3d.cast()?;
            let dxgi: IDXGIFactory2 = dev.GetAdapter()?.GetParent()?;
            let dc = D2D1CreateDevice(&dev, None)?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let d2d = dc.GetFactory()?;
            let dcomp: IDCompositionDevice = DCompositionCreateDevice(&dev)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let format = |family: PCWSTR, weight| -> Result<IDWriteTextFormat> {
                let f = dwrite.CreateTextFormat(
                    family,
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    BASE,
                    w!("en-us"),
                )?;
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                let trim =
                    DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
                f.SetTrimming(&trim, &dwrite.CreateEllipsisTrimmingSign(&f)?)?;
                // Every line equally high, also where a character comes from another font.
                let mut line = [DWRITE_LINE_METRICS::default()];
                let probe = dwrite.CreateTextLayout(&[b'0' as u16], &f, 1e6, 1e4)?;
                if probe.GetLineMetrics(Some(&mut line), &mut 0).is_ok() {
                    f.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, line[0].height, line[0].baseline)?;
                }
                Ok(f)
            };
            let formats = [
                format(w!("Segoe UI Variable Text"), DWRITE_FONT_WEIGHT_NORMAL)?,
                format(w!("Segoe UI Variable Text"), DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
                format(w!("Segoe UI Variable Display"), DWRITE_FONT_WEIGHT_LIGHT)?,
                format(w!("Cascadia Mono"), DWRITE_FONT_WEIGHT_NORMAL)?,
                format(w!("Segoe Fluent Icons"), DWRITE_FONT_WEIGHT_NORMAL)?,
            ];
            let brush = dc.CreateSolidColorBrush(&col([1.0; 4]), None)?;
            let round_caps = d2d.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 1.0,
                    ..Default::default()
                },
                None,
            )?;
            Ok(Gfx {
                done: Fence::new(&d3d).ok(),
                d3d,
                dcomp,
                dxgi,
                dc,
                d2d,
                dwrite,
                brush,
                formats,
                texts: std::array::from_fn(|_| HashMap::new()),
                arcs: HashMap::new(),
                glows: vec![],
                round_caps,
                frame: 0,
            })
        }
    }

    /// Hands memory that nothing uses any more back to Windows. The driver keeps it otherwise.
    pub fn trim(&mut self) {
        for m in &mut self.texts {
            m.clear();
        }
        self.arcs.clear();
        unsafe {
            if let Ok(d) = self.dc.GetDevice() {
                d.ClearResources(0);
            }
            if let Ok(c) = self.d3d.GetImmediateContext() {
                c.Flush();
            }
            if let Ok(d) = self.d3d.cast::<IDXGIDevice3>() {
                d.Trim();
            }
        }
    }

    /// Video memory in use, in MB.
    pub fn memory(&self) -> Result<u64> {
        let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
        unsafe {
            let a: IDXGIAdapter3 = self.d3d.cast::<IDXGIDevice>()?.GetAdapter()?.cast()?;
            a.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info)?;
        }
        Ok(info.CurrentUsage >> 20)
    }
}

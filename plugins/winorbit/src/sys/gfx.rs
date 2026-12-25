//! Direct2D/DirectWrite drawing on DirectComposition swap chains.
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::mem::ManuallyDrop;

use orbit_core::{Col, R, V2};
use windows::core::{w, Interface, Result, PCWSTR};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{CloseHandle, D2DERR_RECREATE_TARGET, HANDLE, HWND};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

/// Decoded image: premultiplied BGRA, top-down.
pub struct Pixels {
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum Font {
    Body,
    Bold,
    Display,
    Mono,
    /// Windows' symbol font.
    Icon,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// Text is laid out once at this size and scaled by the GPU transform, so zooming never
/// re-flows a string or snaps glyphs to whole pixels.
const BASE: f32 = 32.0;

struct Text {
    layout: IDWriteTextLayout,
    natural: f32,
    height: f32,
    limit: f32,
    used: u64,
}

pub struct Image {
    brush: ID2D1BitmapBrush1,
    pub w: f32,
    pub h: f32,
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
    texts: HashMap<u64, Text>,
    glow: Option<(Col, ID2D1RadialGradientBrush)>,
    round_caps: ID2D1StrokeStyle,
    frame: u64,
    done: Option<Fence>,
}

/// Signals when the GPU has finished everything submitted so far.
struct Fence {
    fence: ID3D11Fence,
    ctx: ID3D11DeviceContext4,
    event: HANDLE,
    n: std::cell::Cell<u64>,
}

impl Fence {
    fn new(d3d: &ID3D11Device) -> Result<Fence> {
        unsafe {
            let mut fence: Option<ID3D11Fence> = None;
            d3d.cast::<ID3D11Device5>()?.CreateFence(0, D3D11_FENCE_FLAG_NONE, &mut fence)?;
            let ctx = d3d.GetImmediateContext()?.cast()?;
            let event = CreateEventW(None, false, false, None)?;
            Ok(Fence { fence: fence.expect("fence is set on success"), ctx, event, n: Default::default() })
        }
    }

    fn wait(&self) -> Result<()> {
        let n = self.n.get() + 1;
        self.n.set(n);
        unsafe {
            self.ctx.Signal(&self.fence, n)?;
            self.ctx.Flush();
            self.fence.SetEventOnCompletion(n, self.event)?;
            WaitForSingleObject(self.event, 20);
        }
        Ok(())
    }
}

impl Drop for Fence {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.event);
        }
    }
}

pub struct Surface {
    swap: IDXGISwapChain2,
    pub ready: HANDLE,
    target: Option<ID2D1Bitmap1>,
    _comp: IDCompositionTarget,
    _visual: IDCompositionVisual,
    fx: IDCompositionEffectGroup,
    opacity: f32,
    pub size: (u32, u32),
}

pub struct Offscreen {
    target: ID2D1Bitmap1,
    cpu: ID2D1Bitmap1,
    size: (u32, u32),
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
                texts: HashMap::new(),
                glow: None,
                round_caps,
                frame: 0,
            })
        }
    }

    pub fn surface(&self, hwnd: HWND, w: u32, h: u32) -> Result<Surface> {
        unsafe {
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: w,
                Height: h,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Flags: DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32,
                ..Default::default()
            };
            let swap: IDXGISwapChain2 = self.dxgi.CreateSwapChainForComposition(&self.d3d, &desc, None)?.cast()?;
            swap.SetMaximumFrameLatency(1)?;
            let ready = swap.GetFrameLatencyWaitableObject();
            let comp = self.dcomp.CreateTargetForHwnd(hwnd, true)?;
            let visual = self.dcomp.CreateVisual()?;
            let fx = self.dcomp.CreateEffectGroup()?;
            visual.SetContent(&swap)?;
            visual.SetEffect(&fx)?;
            comp.SetRoot(&visual)?;
            self.dcomp.Commit()?;
            Ok(Surface { swap, ready, target: None, _comp: comp, _visual: visual, fx, opacity: 1.0, size: (w, h) })
        }
    }

    /// Fades a whole surface in the compositor; costs nothing on our side.
    pub fn set_opacity(&self, s: &mut Surface, o: f32) -> Result<()> {
        if s.opacity == o {
            return Ok(());
        }
        s.opacity = o;
        unsafe {
            s.fx.SetOpacity2(o)?;
            self.dcomp.Commit()
        }
    }

    pub fn resize(&self, s: &mut Surface, w: u32, h: u32) -> Result<()> {
        if s.size == (w, h) {
            return Ok(());
        }
        s.target = None;
        s.size = (w, h);
        unsafe {
            self.dc.SetTarget(None);
            s.swap.ResizeBuffers(
                0,
                w,
                h,
                DXGI_FORMAT_UNKNOWN,
                DXGI_SWAP_CHAIN_FLAG(DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0),
            )
        }
    }

    pub fn begin(&mut self, s: &mut Surface, clear: Col) -> Result<()> {
        unsafe {
            if s.target.is_none() {
                let buf: IDXGISurface = s.swap.GetBuffer(0)?;
                let props = D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: FORMAT,
                    dpiX: 96.0,
                    dpiY: 96.0,
                    bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                    colorContext: ManuallyDrop::new(None),
                };
                s.target = Some(self.dc.CreateBitmapFromDxgiSurface(&buf, Some(&props))?);
            }
            self.begin_on(s.target.as_ref(), clear);
        }
        Ok(())
    }

    fn begin_on(&mut self, target: Option<&ID2D1Bitmap1>, clear: Col) {
        self.frame += 1;
        unsafe {
            match target {
                Some(t) => self.dc.SetTarget(t),
                None => self.dc.SetTarget(None),
            }
            self.dc.BeginDraw();
            self.dc.SetTransform(&Matrix3x2::identity());
            self.dc.Clear(Some(&col(clear)));
        }
    }

    pub fn end(&mut self) -> Result<()> {
        if self.texts.len() > 4000 {
            let old = self.frame.saturating_sub(120);
            self.texts.retain(|_, t| t.used > old);
        }
        unsafe { self.dc.EndDraw(None, None) }
    }

    /// Waits (asleep) until the GPU has drawn the frame, typically under a millisecond.
    pub fn finish(&self) -> Result<()> {
        self.done.as_ref().map_or(Ok(()), Fence::wait)
    }

    /// False if Windows has not shown the previous frames yet. Waiting for it here could take
    /// forever, for example while the window is covered.
    pub fn present(&self, s: &Surface, vsync: u32) -> Result<bool> {
        match unsafe { s.swap.Present(vsync, DXGI_PRESENT_DO_NOT_WAIT) } {
            DXGI_ERROR_WAS_STILL_DRAWING => Ok(false),
            r => r.ok().map(|_| true),
        }
    }

    /// Render target without a window, for tests and screenshots.
    pub fn offscreen(&self, w: u32, h: u32) -> Result<Offscreen> {
        let make = |opts| {
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: FORMAT,
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: opts,
                colorContext: ManuallyDrop::new(None),
            };
            unsafe { self.dc.CreateBitmap(D2D_SIZE_U { width: w, height: h }, None, 0, &props) }
        };
        Ok(Offscreen {
            target: make(D2D1_BITMAP_OPTIONS_TARGET)?,
            cpu: make(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW)?,
            size: (w, h),
        })
    }

    pub fn begin_offscreen(&mut self, o: &Offscreen, clear: Col) {
        self.begin_on(Some(&o.target), clear);
    }

    pub fn read(&self, o: &Offscreen) -> Result<Pixels> {
        let (w, h) = o.size;
        unsafe {
            o.cpu.CopyFromBitmap(None, &o.target, None)?;
            let m = o.cpu.Map(D2D1_MAP_OPTIONS_READ)?;
            let row = w as usize * 4;
            let mut data = Vec::with_capacity(row * h as usize);
            for y in 0..h as usize {
                data.extend_from_slice(std::slice::from_raw_parts(m.bits.add(y * m.pitch as usize), row));
            }
            o.cpu.Unmap()?;
            Ok(Pixels { w, h, data })
        }
    }

    pub fn image(&self, p: &Pixels) -> Result<Image> {
        unsafe {
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: FORMAT,
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
                colorContext: ManuallyDrop::new(None),
            };
            let bmp = self.dc.CreateBitmap(
                D2D_SIZE_U { width: p.w, height: p.h },
                Some(p.data.as_ptr() as _),
                p.w * 4,
                &props,
            )?;
            let brush = self.dc.CreateBitmapBrush(
                &bmp,
                Some(&D2D1_BITMAP_BRUSH_PROPERTIES1 {
                    extendModeX: D2D1_EXTEND_MODE_CLAMP,
                    extendModeY: D2D1_EXTEND_MODE_CLAMP,
                    interpolationMode: D2D1_INTERPOLATION_MODE_MULTI_SAMPLE_LINEAR,
                }),
                None,
            )?;
            Ok(Image { brush, w: p.w as f32, h: p.h as f32 })
        }
    }

    // ---- primitives -------------------------------------------------------------------

    fn ink(&self, c: Col) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&col(c)) };
        &self.brush
    }

    pub fn fill(&self, r: &R, radius: f64, c: Col) {
        if c[3] < 0.004 {
            return;
        }
        unsafe {
            // Rounded corners below half a pixel are invisible but cost a tessellation.
            if radius < 0.6 {
                self.dc.FillRectangle(&rect(r), self.ink(c));
            } else {
                let rr = D2D1_ROUNDED_RECT { rect: rect(r), radiusX: radius as f32, radiusY: radius as f32 };
                self.dc.FillRoundedRectangle(&rr, self.ink(c));
            }
        }
    }

    pub fn stroke(&self, r: &R, radius: f64, width: f64, c: Col) {
        if c[3] < 0.004 {
            return;
        }
        let rr = D2D1_ROUNDED_RECT { rect: rect(&r.inset(width / 2.0)), radiusX: radius as f32, radiusY: radius as f32 };
        unsafe { self.dc.DrawRoundedRectangle(&rr, self.ink(c), width as f32, None) }
    }

    pub fn line(&self, a: V2, b: V2, width: f64, c: Col) {
        if c[3] >= 0.004 {
            unsafe { self.dc.DrawLine(pt(a.x, a.y), pt(b.x, b.y), self.ink(c), width as f32, None) }
        }
    }

    pub fn disc(&self, c: V2, r: f64, color: Col) {
        self.fill(&R::new(c.x - r, c.y - r, r * 2.0, r * 2.0), r, color);
    }

    /// Thin elliptical outline, drawn as the few short lines that cross `view`. A single
    /// DrawEllipse this large costs 3 to 6 ms per frame (measured with --shots).
    pub fn orbit(&self, c: V2, rx: f64, ry: f64, width: f64, color: Col, view: &R) {
        let step = (2.4 / rx.max(ry).max(1.0)).sqrt().min(0.3);
        let n = (std::f64::consts::TAU / step).ceil() as usize;
        let at = |i: usize| {
            let (s, k) = (std::f64::consts::TAU * i as f64 / n as f64).sin_cos();
            V2 { x: c.x + rx * k, y: c.y + ry * s }
        };
        let mut a = at(0);
        for i in 1..=n {
            let b = at(i);
            if view.contains(a) || view.contains(b) {
                self.line(a, b, width, color);
            }
            a = b;
        }
    }

    /// Soft radial light. One brush is kept and recoloured only when the theme changes.
    pub fn glow(&mut self, c: V2, r: f64, color: Col) {
        let rgb = [color[0], color[1], color[2], 1.0];
        if self.glow.as_ref().is_none_or(|g| g.0 != rgb) {
            let stop = |p: f32, a: f32| D2D1_GRADIENT_STOP { position: p, color: col([rgb[0], rgb[1], rgb[2], a]) };
            let stops = [stop(0.0, 1.0), stop(0.35, 0.45), stop(0.7, 0.1), stop(1.0, 0.0)];
            let made = unsafe {
                self.dc
                    .CreateGradientStopCollection(
                        &stops,
                        D2D1_COLOR_SPACE_SRGB,
                        D2D1_COLOR_SPACE_SRGB,
                        D2D1_BUFFER_PRECISION_8BPC_UNORM,
                        D2D1_EXTEND_MODE_CLAMP,
                        D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
                    )
                    .and_then(|s| self.dc.CreateRadialGradientBrush(&Default::default(), None, &s))
            };
            self.glow = made.ok().map(|b| (rgb, b));
        }
        let Some((_, b)) = &self.glow else { return };
        unsafe {
            b.SetCenter(pt(c.x, c.y));
            b.SetRadiusX(r as f32);
            b.SetRadiusY(r as f32);
            b.SetOpacity(color[3]);
            let e = D2D1_ELLIPSE { point: pt(c.x, c.y), radiusX: r as f32, radiusY: r as f32 };
            self.dc.FillEllipse(&e, b);
        }
    }

    /// Arc clockwise from `start` (radians, 0 = up) over `sweep`.
    pub fn arc(&self, c: V2, r: f64, start: f64, sweep: f64, width: f64, color: Col) {
        let sweep = sweep.clamp(0.0, std::f64::consts::TAU - 0.003);
        if sweep < 0.002 || r < 1.0 || color[3] < 0.004 {
            return;
        }
        let at = |a: f64| pt(c.x + r * a.sin(), c.y - r * a.cos());
        let seg = D2D1_ARC_SEGMENT {
            point: at(start + sweep),
            size: D2D_SIZE_F { width: r as f32, height: r as f32 },
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: if sweep > std::f64::consts::PI { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
        };
        self.path(at(start), false, |s| unsafe { s.AddArc(&seg) }, |g| unsafe {
            self.dc.DrawGeometry(g, self.ink(color), width as f32, &self.round_caps)
        });
    }

    fn path(&self, start: D2D_POINT_2F, filled: bool, add: impl FnOnce(&ID2D1GeometrySink), draw: impl FnOnce(&ID2D1PathGeometry)) {
        unsafe {
            let Ok(g) = self.d2d.CreatePathGeometry() else { return };
            let Ok(sink) = g.Open() else { return };
            sink.BeginFigure(start, if filled { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
            add(&sink);
            sink.EndFigure(if filled { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
            if sink.Close().is_ok() {
                draw(&g);
            }
        }
    }

    /// Area chart of values in 0..=1, newest at the right edge.
    pub fn chart(&self, r: &R, values: impl ExactSizeIterator<Item = f32>, cap: usize, c: Col) {
        let n = values.len();
        if n < 2 || r.w < 4.0 || c[3] < 0.004 {
            return;
        }
        let dx = r.w / (cap - 1) as f64;
        let x0 = r.right() - dx * (n - 1) as f64;
        let pts: Vec<D2D_POINT_2F> = values
            .enumerate()
            .map(|(i, v)| pt(x0 + dx * i as f64, r.bottom() - r.h * v.clamp(0.0, 1.0) as f64))
            .collect();
        let area = [c[0], c[1], c[2], c[3] * 0.16];
        self.path(
            pt(x0, r.bottom()),
            true,
            |s| unsafe {
                s.AddLines(&pts);
                s.AddLine(pt(r.right(), r.bottom()));
            },
            |g| unsafe { self.dc.FillGeometry(g, self.ink(area), None) },
        );
        self.path(pts[0], false, |s| unsafe { s.AddLines(&pts[1..]) }, |g| unsafe {
            self.dc.DrawGeometry(g, self.ink(c), (r.h as f32 * 0.02).clamp(1.0, 2.5), &self.round_caps)
        });
    }

    pub fn clip<T>(&mut self, r: &R, f: impl FnOnce(&mut Gfx) -> T) -> T {
        self.push_clip(r);
        let out = f(self);
        self.pop_clip();
        out
    }

    pub fn push_clip(&self, r: &R) {
        unsafe { self.dc.PushAxisAlignedClip(&rect(r), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) }
    }

    pub fn pop_clip(&self) {
        unsafe { self.dc.PopAxisAlignedClip() }
    }

    /// Draws `img` covering `r` (cropping the overflow) with rounded corners.
    pub fn draw_image(&self, img: &Image, r: &R, radius: f64, alpha: f32) {
        if alpha < 0.004 || r.w < 0.5 || r.h < 0.5 {
            return;
        }
        let k = (r.w as f32 / img.w).max(r.h as f32 / img.h);
        let c = r.center();
        let m = Matrix3x2 {
            M11: k,
            M12: 0.0,
            M21: 0.0,
            M22: k,
            M31: c.x as f32 - img.w * k / 2.0,
            M32: c.y as f32 - img.h * k / 2.0,
        };
        unsafe {
            img.brush.SetTransform(&m);
            img.brush.SetOpacity(alpha);
            if radius < 0.6 {
                self.dc.FillRectangle(&rect(r), &img.brush);
            } else {
                let rr = D2D1_ROUNDED_RECT { rect: rect(r), radiusX: radius as f32, radiusY: radius as f32 };
                self.dc.FillRoundedRectangle(&rr, &img.brush);
            }
        }
    }

    // ---- text -------------------------------------------------------------------------

    fn layout(&mut self, s: &str, f: Font) -> Option<&mut Text> {
        let mut h = DefaultHasher::new();
        (s, f).hash(&mut h);
        let key = h.finish();
        if !self.texts.contains_key(&key) {
            let u: Vec<u16> = s.encode_utf16().collect();
            unsafe {
                let layout = self.dwrite.CreateTextLayout(&u, &self.formats[f as usize], 1e6, 1e4).ok()?;
                let mut m = DWRITE_TEXT_METRICS::default();
                layout.GetMetrics(&mut m).ok()?;
                let t = Text { layout, natural: m.widthIncludingTrailingWhitespace, height: m.height, limit: 1e6, used: 0 };
                self.texts.insert(key, t);
            }
        }
        let frame = self.frame;
        let t = self.texts.get_mut(&key)?;
        t.used = frame;
        Some(t)
    }

    pub fn text_width(&mut self, s: &str, f: Font, px: f64) -> f64 {
        self.layout(s, f).map_or(0.0, |t| t.natural as f64 * px / BASE as f64)
    }

    /// Draws one line (or several when `s` has newlines) with its top at `y`, ellipsised to
    /// `max_w`. Returns the drawn width.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, s: &str, f: Font, px: f64, x: f64, y: f64, max_w: f64, align: Align, mut c: Col) -> f64 {
        // Sub-legible text fades out instead of popping.
        c[3] *= orbit_core::smooth(4.5, 7.5, px) as f32;
        if c[3] < 0.01 || max_w < px || s.is_empty() {
            return 0.0;
        }
        let k = px as f32 / BASE;
        let avail = max_w as f32 / k;
        let Some(t) = self.layout(s, f) else { return 0.0 };
        let limit = if t.natural <= avail { 1e6 } else { avail };
        if (t.limit - limit).abs() > 0.5 {
            t.limit = limit;
           
            unsafe { t.layout.SetMaxWidth(limit).ok() };
        }
        let width = t.natural.min(avail) * k;
        let layout = t.layout.clone();
        let x = match align {
            Align::Left => x as f32,
            Align::Center => x as f32 - width / 2.0,
            Align::Right => x as f32 - width,
        };
        unsafe {
            self.dc.SetTransform(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: x, M32: y as f32 });
            self.dc.DrawTextLayout(
                D2D_POINT_2F::default(),
                &layout,
                self.ink(c),
                D2D1_DRAW_TEXT_OPTIONS_NO_SNAP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            );
            self.dc.SetTransform(&Matrix3x2::identity());
        }
        width as f64
    }

    pub fn text_height(&mut self, s: &str, f: Font, px: f64) -> f64 {
        self.layout(s, f).map_or(0.0, |t| t.height as f64 * px / BASE as f64)
    }
}

/// True when the GPU device is gone and everything must be recreated.
pub fn device_lost(e: &windows::core::Error) -> bool {
    [DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, D2DERR_RECREATE_TARGET].contains(&e.code())
}

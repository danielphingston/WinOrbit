//! Swap chains on windows: create, resize, draw and present.

use std::mem::ManuallyDrop;

use orbit_core::Col;
use windows::core::{Interface, Result};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;

use super::{col, Fence, Gfx, FORMAT};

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

impl Gfx {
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
    /// Returns true if the opacity changed (caller should [`Gfx::commit`]).
    pub fn set_opacity(&self, s: &mut Surface, o: f32) -> Result<bool> {
        if s.opacity == o {
            return Ok(false);
        }
        s.opacity = o;
        unsafe { s.fx.SetOpacity2(o)? };
        Ok(true)
    }

    pub fn commit(&self) -> Result<()> {
        unsafe { self.dcomp.Commit() }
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

    pub(super) fn begin_on(&mut self, target: Option<&ID2D1Bitmap1>, clear: Col) {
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
        let total: usize = self.texts.iter().map(std::collections::HashMap::len).sum();
        if total > 1024 || (total > 256 && self.frame & 127 == 0) {
            let old = self.frame.saturating_sub(if total > 1024 { 120 } else { 240 });
            for m in &mut self.texts {
                m.retain(|_, t| t.used > old);
            }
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

    /// Commits a frame immediately without waiting for vblank (used before showing a hidden window).
    pub fn present_now(&self, s: &Surface) -> Result<()> {
        unsafe { s.swap.Present(0, DXGI_PRESENT(0)).ok() }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        if !self.ready.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.ready);
            }
        }
    }
}

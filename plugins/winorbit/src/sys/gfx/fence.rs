//! Waiting for the GPU to finish what was submitted.

use windows::core::{Interface, Result};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

/// Signals when the GPU has finished everything submitted so far.
pub(super) struct Fence {
    fence: ID3D11Fence,
    ctx: ID3D11DeviceContext4,
    event: HANDLE,
    n: std::cell::Cell<u64>,
}

impl Fence {
    pub(super) fn new(d3d: &ID3D11Device) -> Result<Fence> {
        unsafe {
            let mut fence: Option<ID3D11Fence> = None;
            d3d.cast::<ID3D11Device5>()?.CreateFence(0, D3D11_FENCE_FLAG_NONE, &mut fence)?;
            let ctx = d3d.GetImmediateContext()?.cast()?;
            let event = CreateEventW(None, false, false, None)?;
            Ok(Fence { fence: fence.expect("fence is set on success"), ctx, event, n: Default::default() })
        }
    }

    pub(super) fn wait(&self) -> Result<()> {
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

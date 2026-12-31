//! What the player needs of Windows before it can begin.
use windows::core::{s, w, Interface, Result, HRESULT};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

use crate::sys::gfx::Pixels;

/// The functions that are needed of a library that some editions of Windows come without. Linking to it would keep
/// the program from starting there.
type Startup = unsafe extern "system" fn(u32, u32) -> HRESULT;
type Attributes = unsafe extern "system" fn(*mut Option<IMFAttributes>, u32) -> HRESULT;
type Manager = unsafe extern "system" fn(*mut u32, *mut Option<IMFDXGIDeviceManager>) -> HRESULT;
type Found = unsafe extern "system" fn() -> isize;

pub(super) struct Mf {
    pub startup: Startup,
    pub attributes: Attributes,
    pub manager: Manager,
}

impl Mf {
    pub unsafe fn load() -> Result<Mf> {
        let lib = LoadLibraryW(w!("mfplat.dll"))?;
        let find = |name| GetProcAddress(lib, name).ok_or_else(windows::core::Error::from_win32);
        Ok(Mf {
            startup: std::mem::transmute::<Found, Startup>(find(s!("MFStartup"))?),
            attributes: std::mem::transmute::<Found, Attributes>(find(s!("MFCreateAttributes"))?),
            manager: std::mem::transmute::<Found, Manager>(find(s!("MFCreateDXGIDeviceManager"))?),
        })
    }
}

pub(super) unsafe fn device() -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let mut last = Err(E_FAIL.into());
    let plain = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
    let tries = [
        (D3D_DRIVER_TYPE_HARDWARE, plain | D3D11_CREATE_DEVICE_VIDEO_SUPPORT),
        (D3D_DRIVER_TYPE_HARDWARE, plain),
        (D3D_DRIVER_TYPE_WARP, plain),
    ];
    for (driver, flags) in tries {
        let (mut d, mut c) = (None, None);
        last = D3D11CreateDevice(None, driver, None, flags, None, D3D11_SDK_VERSION, Some(&mut d), None, Some(&mut c));
        if let (Ok(()), Some(d), Some(c)) = (&last, d, c) {
            // The decoder works on threads of its own.
            if let Ok(m) = d.cast::<ID3D11Multithread>() {
                let _ = m.SetMultithreadProtected(true);
            }
            return Ok((d, c));
        }
    }
    Err(last.err().unwrap_or(E_FAIL.into()))
}

/// The picture in a texture, by way of the main memory.
pub(super) unsafe fn read(device: &ID3D11Device, context: &ID3D11DeviceContext, t: &ID3D11Texture2D) -> Result<Pixels> {
    let mut d = D3D11_TEXTURE2D_DESC::default();
    t.GetDesc(&mut d);
    let (w, h) = (d.Width, d.Height);
    (d.Usage, d.BindFlags, d.CPUAccessFlags) = (D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32);
    let mut copy = None;
    device.CreateTexture2D(&d, None, Some(&mut copy))?;
    let copy = copy.ok_or(E_FAIL)?;
    context.CopyResource(&copy, t);
    let mut m = D3D11_MAPPED_SUBRESOURCE::default();
    context.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h as usize {
        let row = (m.pData as *const u8).add(y * m.RowPitch as usize);
        data.extend_from_slice(std::slice::from_raw_parts(row, w as usize * 4));
    }
    context.Unmap(&copy, 0);
    data.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
    Ok(Pixels { data, w, h })
}

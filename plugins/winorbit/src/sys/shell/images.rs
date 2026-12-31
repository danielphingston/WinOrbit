//! Icons, thumbnails and picture files.

use std::cell::RefCell;
use std::path::Path;

use windows::core::Result;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;

use crate::sys::gfx::Pixels;
use crate::sys::wide;

// ---- images ---------------------------------------------------------------------------

/// Icon or thumbnail for a parsing name (file path or `shell:AppsFolder\<id>`).
pub fn shell_image(name: &str, px: i32, icon_only: bool) -> Option<Pixels> {
    unsafe {
        let f: IShellItemImageFactory = SHCreateItemFromParsingName(wide(name).p(), None).ok()?;
        let flags = SIIGBF_BIGGERSIZEOK | if icon_only { SIIGBF_ICONONLY } else { SIIGBF_RESIZETOFIT };
        let bmp = f.GetImage(SIZE { cx: px, cy: px }, flags).ok()?;
        let out = read_bitmap(bmp);
        let _ = DeleteObject(bmp);
        out.map(|p| if icon_only { unframe(p) } else { p })
    }
}

/// Icons without a large version come back as a 48 px image centred in a big framed square.
/// Cuts out the actual icon.
fn unframe(p: Pixels) -> Pixels {
    const KEEP: u32 = 56;
    if p.w < 90 || p.w != p.h {
        return p;
    }
    let (lo, hi) = ((p.w - KEEP) / 2, (p.w + KEEP) / 2);
    let alpha = |x: u32, y: u32| p.data[((y * p.w + x) * 4 + 3) as usize];
    let margin = 12;
    for y in margin..p.h - margin {
        for x in margin..p.w - margin {
            let inside = (lo..hi).contains(&x) && (lo..hi).contains(&y);
            if !inside && alpha(x, y) > 8 {
                return p;
            }
        }
    }
    let row = |y: u32| ((y * p.w + lo) * 4) as usize..((y * p.w + hi) * 4) as usize;
    Pixels { w: KEEP, h: KEEP, data: (lo..hi).flat_map(|y| p.data[row(y)].iter().copied()).collect() }
}

unsafe fn read_bitmap(bmp: HBITMAP) -> Option<Pixels> {
    let mut b = BITMAP::default();
    if GetObjectW(bmp, size_of::<BITMAP>() as i32, Some(&mut b as *mut _ as _)) == 0 {
        return None;
    }
    let (w, h) = (b.bmWidth, b.bmHeight.abs());
    let len = usize::try_from(w).ok().and_then(|w| usize::try_from(h).ok()?.checked_mul(w)?.checked_mul(4)).filter(|&n| n > 0)?;
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut data = vec![0u8; len];
    let dc = GetDC(None);
    if dc.is_invalid() {
        return None;
    }
    let n = GetDIBits(dc, bmp, 0, h as u32, Some(data.as_mut_ptr() as _), &mut info, DIB_RGB_COLORS);
    ReleaseDC(None, dc);
    if n == 0 {
        return None;
    }
    // Opaque thumbnails come back with an empty alpha channel.
    if data.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        data.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
    }
    Some(Pixels { w: w as u32, h: h as u32, data })
}

thread_local! {
    static WIC: RefCell<Option<IWICImagingFactory>> = const { RefCell::new(None) };
}

fn wic_factory() -> Result<IWICImagingFactory> {
    WIC.with(|cell| {
        if let Some(f) = cell.borrow().as_ref() {
            return Ok(f.clone());
        }
        let f: IWICImagingFactory = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)? };
        *cell.borrow_mut() = Some(f.clone());
        Ok(f)
    })
}

/// Decodes an image file, scaled down to at most `max` on its longer side.
pub fn load_image(path: &str, max: u32) -> Option<Pixels> {
    let open = |wic: &IWICImagingFactory| unsafe {
        wic.CreateDecoderFromFilename(wide(path).p(), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)
    };
    decode(open, max)
}

/// The same for the contents of an image file.
pub fn read_image(data: &[u8], max: u32) -> Option<Pixels> {
    let stream = unsafe { SHCreateMemStream(Some(data)) }?;
    decode(|wic| unsafe { wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand) }, max)
}

fn decode(open: impl FnOnce(&IWICImagingFactory) -> Result<IWICBitmapDecoder>, max: u32) -> Option<Pixels> {
    let go = || -> Result<Pixels> {
        unsafe {
            let wic = wic_factory()?;
            let dec = open(&wic)?;
            let frame = dec.GetFrame(0)?;
            let (mut w, mut h) = (0, 0);
            frame.GetSize(&mut w, &mut h)?;
            let k = (max as f32 / w.max(h) as f32).min(1.0);
            let (w, h) = (((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1));
            let scaler = wic.CreateBitmapScaler()?;
            scaler.Initialize(&frame, w, h, WICBitmapInterpolationModeFant)?;
            let conv = wic.CreateFormatConverter()?;
            conv.Initialize(
                &scaler,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?;
            let mut data = vec![0u8; (w * h * 4) as usize];
            conv.CopyPixels(std::ptr::null(), w * 4, &mut data)?;
            Ok(Pixels { w, h, data })
        }
    };
    go().ok()
}

pub fn save_png(p: &Pixels, path: &Path) -> Result<()> {
    unsafe {
        let wic = wic_factory()?;
        let stream = wic.CreateStream()?;
        stream.InitializeFromFilename(wide(&path.to_string_lossy()).p(), GENERIC_WRITE.0)?;
        let enc = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        enc.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.expect("frame is set on success");
        frame.Initialize(None)?;
        frame.SetSize(p.w, p.h)?;
        let mut fmt = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut fmt)?;
        frame.WritePixels(p.h, p.w * 4, &p.data)?;
        frame.Commit()?;
        enc.Commit()
    }
}

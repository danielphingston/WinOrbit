//! Pages of PDF files, drawn by Windows itself.
use std::cell::RefCell;
use std::sync::Arc;

use windows::core::{Result, GUID, HSTRING};
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Storage::StorageFile;
use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};

use super::gfx::Pixels;
use super::shell::read_image;

/// Bitmaps need no compressing only to be read again.
const BMP: GUID = GUID::from_u128(0x69be8bb4_d66d_47c8_865a_ed1589433782);

thread_local! {
    /// The last document stays open: one page is mostly followed by the next.
    static OPEN: RefCell<Option<(Arc<str>, PdfDocument)>> = const { RefCell::new(None) };
}

fn document(path: &Arc<str>) -> Result<PdfDocument> {
    if let Some(d) = OPEN.with_borrow(|o| o.as_ref().filter(|o| o.0 == *path).map(|o| o.1.clone())) {
        return Ok(d);
    }
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(&**path))?.get()?;
    let d = PdfDocument::LoadFromFileAsync(&file)?.get()?;
    OPEN.set(Some((path.clone(), d.clone())));
    Ok(d)
}

/// The width and height of every page. Fails for files that are broken or need a password.
pub fn pages(path: &Arc<str>) -> Result<Vec<(f32, f32)>> {
    OPEN.set(None); // it may have changed
    let d = document(path)?;
    // Asking for the size of each of thousands of pages takes a while. Later ones are as large as the last one asked for.
    const ASKED: u32 = 400;
    let n = d.PageCount()?;
    let mut out = Vec::with_capacity(n as usize);
    for i in 0..n.min(ASKED) {
        let s = d.GetPage(i)?.Size()?;
        out.push((s.Width.max(1.0), s.Height.max(1.0)));
    }
    let last = out.last().copied().unwrap_or((612.0, 792.0));
    out.resize(n as usize, last);
    Ok(out)
}

/// One page, `px` pixels on its longer side.
pub fn page(path: &Arc<str>, n: u32, px: u32) -> Option<Pixels> {
    let go = || -> Result<Vec<u8>> {
        let page = document(path)?.GetPage(n)?;
        let size = page.Size()?;
        let how = PdfPageRenderOptions::new()?;
        how.SetDestinationWidth((px as f32 * size.Width / size.Width.max(size.Height)).round().max(1.0) as u32)?;
        how.SetBitmapEncoderId(BMP)?;
        let out = InMemoryRandomAccessStream::new()?;
        page.RenderWithOptionsToStreamAsync(&out, &how)?.get()?;
        let len = out.Size()? as u32;
        let from = DataReader::CreateDataReader(&out.GetInputStreamAt(0)?)?;
        from.LoadAsync(len)?.get()?;
        let mut data = vec![0u8; len as usize];
        from.ReadBytes(&mut data)?;
        Ok(data)
    };
    read_image(&go().ok()?, px)
}

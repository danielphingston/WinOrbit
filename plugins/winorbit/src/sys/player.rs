//! What Windows knows about the programs that play music and films. The caller initializes COM.
use windows::core::{Interface, Result, HSTRING};
use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as Sessions;
use windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status;
use windows::Storage::Streams::DataReader;

use super::gfx::Pixels;
use super::shell::read_image;

pub struct Players(Sessions);

/// Tells one title from another.
pub type Title = (HSTRING, HSTRING);

impl Players {
    pub fn new() -> Result<Players> {
        Ok(Players(Sessions::RequestAsync()?.get()?))
    }

    pub fn playing(&self) -> bool {
        let any = || -> Result<bool> {
            let all = self.0.GetSessions()?;
            let on = |i| -> Result<bool> { Ok(all.GetAt(i)?.GetPlaybackInfo()?.PlaybackStatus()? == Status::Playing) };
            Ok((0..all.Size()?).any(|i| on(i).unwrap_or(false)))
        };
        any().unwrap_or(false)
    }

    /// The title that plays, and its cover unless the title is `known`.
    pub fn cover(&self, known: Option<&Title>) -> Result<(Title, Option<Pixels>)> {
        const MOST: u64 = 16 << 20;
        let now = self.0.GetCurrentSession()?;
        if now.as_raw().is_null() {
            return Ok(Default::default());
        }
        let about = now.TryGetMediaPropertiesAsync()?.get()?;
        let title = (about.Title()?, about.Artist()?);
        if known == Some(&title) {
            return Ok((title, None));
        }
        let picture = || -> Result<Vec<u8>> {
            let file = about.Thumbnail()?.OpenReadAsync()?.get()?;
            let size = file.Size()?.min(MOST) as u32;
            let reader = DataReader::CreateDataReader(&file.GetInputStreamAt(0)?)?;
            let mut data = vec![0; reader.LoadAsync(size)?.get()? as usize];
            reader.ReadBytes(&mut data)?;
            Ok(data)
        };
        Ok((title, picture().ok().and_then(|data| read_image(&data, 128))))
    }
}

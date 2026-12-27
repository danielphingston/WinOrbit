//! Hears what the computer plays (WASAPI loopback), never the microphone. The caller initializes COM.
use windows::core::Result;
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::CLSCTX_ALL;

use super::audio::{all, id};
use crate::data::spectrum::HZ;

fn output() -> Result<IMMDevice> {
    unsafe { all()?.GetDefaultAudioEndpoint(eRender, eConsole) }
}

/// Whether anything plays, asked without opening the device.
pub fn sounds() -> bool {
    let peak = || unsafe { output()?.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None)?.GetPeakValue() };
    peak().is_ok_and(|p| p > 0.0005)
}

pub struct Ear {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    id: String,
}

impl Ear {
    /// Windows mixes down to one channel at HZ, whatever the device runs at.
    pub fn open() -> Result<Ear> {
        unsafe {
            let device = output()?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            let format = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16,
                nChannels: 1,
                nSamplesPerSec: HZ,
                nAvgBytesPerSec: HZ * 2,
                nBlockAlign: 2,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            let flags = AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 2_000_000, 0, &format, None)?; // 0.2 s of room
            let capture = client.GetService()?;
            client.Start()?;
            Ok(Ear { client, capture, id: id(&device)? })
        }
    }

    /// Another output is the default now. This one still answers, but nothing plays on it any more.
    pub fn left(&self) -> bool {
        output().and_then(|d| unsafe { id(&d) }).is_ok_and(|id| id != self.id)
    }

    /// Appends what came in since the last call. An error when the device is gone.
    pub fn read(&self, out: &mut Vec<f32>) -> Result<()> {
        unsafe {
            while self.capture.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                self.capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    out.resize(out.len() + frames as usize, 0.0);
                } else {
                    let new = std::slice::from_raw_parts(data as *const i16, frames as usize);
                    out.extend(new.iter().map(|v| *v as f32 / 32768.0));
                }
                self.capture.ReleaseBuffer(frames)?;
            }
        }
        Ok(())
    }
}

impl Drop for Ear {
    fn drop(&mut self) {
        let _ = unsafe { self.client.Stop() };
    }
}

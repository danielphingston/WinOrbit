//! Plays videos. Windows decodes them on the graphics card, and this hands the pictures over one by one, so that they can
//! be drawn like any other picture.
//!
//! All of it happens on a thread and a graphics device of its own: opening a file can take seconds, and neither that nor a
//! broken video driver may hold up the window.
mod device;

use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::core::{implement, Interface, Result, BSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::IDXGIResource;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::*;

use super::gfx::Pixels;
use device::{device, read, Mf};

/// Pictures that are written in turn, so that none is overwritten while it is drawn.
const SLOTS: usize = 3;
/// The longest side of a picture, and of one that is copied through the main memory.
const LARGEST: u32 = 3840;
const LARGEST_COPY: u32 = 1600;

enum Do {
    Play(bool),
    Seek(f64),
    Mute(bool),
    Copy,
    Event,
}

#[derive(Clone)]
pub enum Frame {
    /// A texture that the other device can open, and which of them.
    Shared(isize, usize),
    Copied(Arc<Pixels>),
}

/// How things stand.
#[derive(Clone, Default)]
pub struct Now {
    /// The length and the size are known.
    pub ready: bool,
    pub failed: bool,
    pub playing: bool,
    pub ended: bool,
    pub seeking: bool,
    /// In seconds.
    pub at: f64,
    pub length: f64,
    pub size: (u32, u32),
    pub frame: Option<Frame>,
    /// Counts the pictures.
    pub serial: u64,
}

/// Dropping it ends it.
pub struct Video {
    tell: Sender<Do>,
    now: Arc<Mutex<Now>>,
}

impl Video {
    /// Begins to play a file.
    pub fn play(path: &str, muted: bool) -> Video {
        let (tell, orders) = channel();
        let now = Arc::new(Mutex::new(Now { playing: true, ..Default::default() }));
        let (path, events, shared) = (path.to_string(), tell.clone(), now.clone());
        std::thread::spawn(move || {
            let done = unsafe { run(&path, muted, events, &orders, &shared) };
            if let Err(e) = done {
                crate::store::log(&format!("video: {e}"));
                let mut n = shared.lock().unwrap_or_else(|e| e.into_inner());
                (n.failed, n.playing) = (true, false);
            }
        });
        Video { tell, now }
    }

    pub fn now(&self) -> Now {
        self.now.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set_playing(&self, on: bool) {
        self.now.lock().unwrap_or_else(|e| e.into_inner()).playing = on;
        let _ = self.tell.send(Do::Play(on));
    }

    pub fn seek(&self, to: f64) {
        self.now.lock().unwrap_or_else(|e| e.into_inner()).seeking = true;
        let _ = self.tell.send(Do::Seek(to));
    }

    pub fn mute(&self, on: bool) {
        let _ = self.tell.send(Do::Mute(on));
    }

    /// The textures cannot be opened over there, so the pictures have to come another way.
    pub fn copy_instead(&self) {
        let _ = self.tell.send(Do::Copy);
    }
}

/// Wakes the thread. What happened is read from the player itself.
#[implement(IMFMediaEngineNotify)]
struct Notify(Mutex<Sender<Do>>);

impl IMFMediaEngineNotify_Impl for Notify_Impl {
    fn EventNotify(&self, _: u32, _: usize, _: u32) -> Result<()> {
        if let Ok(s) = self.0.lock() {
            let _ = s.send(Do::Event);
        }
        Ok(())
    }
}

struct Player {
    engine: IMFMediaEngine,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    textures: Vec<ID3D11Texture2D>,
    size: (u32, u32),
    copy: bool,
    next: usize,
}

impl Drop for Player {
    fn drop(&mut self) {
        unsafe { _ = self.engine.Shutdown() };
    }
}

unsafe fn run(path: &str, muted: bool, events: Sender<Do>, orders: &Receiver<Do>, now: &Arc<Mutex<Now>>) -> Result<()> {
    CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
    let mf = Mf::load()?;
    (mf.startup)(MF_VERSION, 0).ok()?;
    let (device, context) = device()?;
    let (mut token, mut manager, mut how) = (0, None, None);
    (mf.manager)(&mut token, &mut manager).ok()?;
    (mf.attributes)(&mut how, 3).ok()?;
    let (manager, how) = (manager.ok_or(E_FAIL)?, how.ok_or(E_FAIL)?);
    manager.ResetDevice(&device, token)?;
    let notify: IMFMediaEngineNotify = Notify(Mutex::new(events)).into();
    how.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)?;
    how.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &manager)?;
    how.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32)?;
    let maker: IMFMediaEngineClassFactory = CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
    let engine = maker.CreateInstance(0, &how)?;
    let mut p = Player { engine, device, context, textures: vec![], size: (0, 0), copy: false, next: 0 };
    p.engine.SetMuted(muted)?;
    p.engine.SetAutoPlay(true)?;
    p.engine.SetSource(&BSTR::from(path))?;
    p.engine.Play()?;
    // Until when to look for a new picture although nothing plays, as after going to another place.
    let mut busy = Instant::now() + Duration::from_secs(3);
    loop {
        if Arc::strong_count(now) < 2 {
            return Ok(()); // the other end was dropped
        }
        let playing = !p.engine.IsPaused().as_bool() && !p.engine.IsEnded().as_bool();
        let order = if playing || Instant::now() < busy {
            std::thread::sleep(Duration::from_millis(3));
            orders.try_recv().ok()
        } else {
            match orders.recv_timeout(Duration::from_millis(250)) {
                Ok(o) => Some(o),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            }
        };
        let mut quiet = true;
        for o in order.into_iter().chain(orders.try_iter()) {
            // An order that is refused, as going to another place in some files, does not end the video.
            let _ = match o {
                Do::Play(true) => {
                    if p.engine.IsEnded().as_bool() {
                        let _ = p.engine.SetCurrentTime(0.0);
                    }
                    p.engine.Play()
                }
                Do::Play(false) => p.engine.Pause(),
                Do::Seek(to) => p.engine.SetCurrentTime(to),
                Do::Mute(on) => p.engine.SetMuted(on),
                Do::Copy => {
                    (p.copy, p.size) = (true, (0, 0));
                    Ok(())
                }
                Do::Event => continue,
            };
            (quiet, busy) = (false, Instant::now() + Duration::from_millis(1500));
        }
        if let Ok(e) = p.engine.GetError() {
            return Err(windows::core::Error::from(e.GetExtendedErrorCode().err().map_or(E_FAIL, |e| e.code())));
        }
        let frame = p.picture()?;
        let mut n = now.lock().unwrap_or_else(|e| e.into_inner());
        n.ready = p.engine.GetReadyState() >= MF_MEDIA_ENGINE_READY_HAVE_METADATA.0 as u16;
        n.size = p.native();
        n.length = Some(p.engine.GetDuration()).filter(|d| d.is_finite()).unwrap_or(0.0);
        (n.at, n.seeking, n.ended) = (p.engine.GetCurrentTime(), p.engine.IsSeeking().as_bool(), p.engine.IsEnded().as_bool());
        if quiet && n.ready {
            n.playing = !p.engine.IsPaused().as_bool() && !n.ended;
        }
        if let Some(f) = frame {
            (n.frame, n.serial) = (Some(f), n.serial + 1);
        }
    }
}

impl Player {
    unsafe fn native(&self) -> (u32, u32) {
        let (mut w, mut h) = (0, 0);
        let _ = self.engine.GetNativeVideoSize(Some(&mut w), Some(&mut h));
        (w, h)
    }

    /// The next picture, if it is time for one.
    unsafe fn picture(&mut self) -> Result<Option<Frame>> {
        let native = self.native();
        if native.0 == 0 || native.1 == 0 {
            return Ok(None);
        }
        // The wrapper of the crate does not tell "yes" from "not yet".
        let mut at = 0i64;
        if (Interface::vtable(&self.engine).OnVideoStreamTick)(self.engine.as_raw(), &mut at) != S_OK {
            return Ok(None);
        }
        if self.size != native {
            self.make(native)?;
        }
        let t = &self.textures[self.next];
        let mut d = D3D11_TEXTURE2D_DESC::default();
        t.GetDesc(&mut d);
        let to = RECT { left: 0, top: 0, right: d.Width as i32, bottom: d.Height as i32 };
        self.engine.TransferVideoFrame(t, None, &to, None)?;
        if self.copy {
            return read(&self.device, &self.context, t).map(|p| Some(Frame::Copied(Arc::new(p))));
        }
        self.finish()?;
        let Ok(handle) = t.cast::<IDXGIResource>()?.GetSharedHandle() else {
            self.copy = true;
            return Ok(None);
        };
        let slot = self.next;
        self.next = (slot + 1) % SLOTS;
        Ok(Some(Frame::Shared(handle.0 as isize, slot)))
    }

    unsafe fn make(&mut self, native: (u32, u32)) -> Result<()> {
        let most = if self.copy { LARGEST_COPY } else { LARGEST } as f64;
        let k = (most / native.0.max(native.1) as f64).min(1.0);
        let desc = D3D11_TEXTURE2D_DESC {
            Width: ((native.0 as f64 * k) as u32).max(2),
            Height: ((native.1 as f64 * k) as u32).max(2),
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BindFlags: (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).0 as u32,
            MiscFlags: if self.copy { 0 } else { D3D11_RESOURCE_MISC_SHARED.0 as u32 },
            ..Default::default()
        };
        self.textures.clear();
        for _ in 0..SLOTS {
            let mut t = None;
            self.device.CreateTexture2D(&desc, None, Some(&mut t))?;
            self.textures.extend(t);
        }
        (self.size, self.next) = (native, 0);
        Ok(())
    }

    /// Waits until the graphics card is done with the picture: nothing else keeps the other device from drawing half of it.
    unsafe fn finish(&self) -> Result<()> {
        let mut q = None;
        self.device.CreateQuery(&D3D11_QUERY_DESC { Query: D3D11_QUERY_EVENT, MiscFlags: 0 }, Some(&mut q))?;
        let q: ID3D11Asynchronous = q.ok_or(E_FAIL)?.cast()?;
        self.context.End(&q);
        self.context.Flush();
        let until = Instant::now() + Duration::from_millis(50);
        while Instant::now() < until {
            let mut done = BOOL(0);
            self.context.GetData(&q, Some(&mut done as *mut _ as _), 4, 0)?;
            if done.as_bool() {
                break;
            }
            std::thread::sleep(Duration::from_micros(500));
        }
        Ok(())
    }
}

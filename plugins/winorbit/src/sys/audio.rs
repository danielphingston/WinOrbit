//! Where sound comes out, and how loud. The caller initializes COM.
use std::ffi::c_void;
use std::ptr::null;

use windows::core::{Interface, Result, GUID, HRESULT, PCWSTR, IUnknown};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;

use super::wide;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Sound {
    /// 0 to 100.
    pub level: u8,
    pub muted: bool,
}

pub struct Output {
    pub id: String,
    pub name: String,
    /// The one in use.
    pub on: bool,
}

const FRIENDLY_NAME: PROPERTYKEY =
    PROPERTYKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };

pub(super) fn all() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

fn volume() -> Result<IAudioEndpointVolume> {
    unsafe { all()?.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate(CLSCTX_ALL, None) }
}

pub fn state() -> Result<Sound> {
    let v = volume()?;
    unsafe { Ok(Sound { level: (v.GetMasterVolumeLevelScalar()? * 100.0).round() as u8, muted: v.GetMute()?.as_bool() }) }
}

/// 0 to 1. Turning it up also ends the silence.
pub fn set(level: f32) -> Result<()> {
    let v = volume()?;
    unsafe {
        if level > v.GetMasterVolumeLevelScalar()? {
            v.SetMute(false, null())?;
        }
        v.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), null())
    }
}

pub fn change(by: f32) -> Result<()> {
    set(unsafe { volume()?.GetMasterVolumeLevelScalar()? } + by)
}

pub fn toggle_mute() -> Result<()> {
    let v = volume()?;
    unsafe { v.SetMute(!v.GetMute()?.as_bool(), null()) }
}

pub(super) unsafe fn id(d: &IMMDevice) -> Result<String> {
    let p = d.GetId()?;
    let id = p.to_string().unwrap_or_default();
    CoTaskMemFree(Some(p.0 as _));
    Ok(id)
}

pub fn outputs() -> Result<Vec<Output>> {
    unsafe {
        let all = all()?;
        let now = all.GetDefaultAudioEndpoint(eRender, eMultimedia).and_then(|d| id(&d)).unwrap_or_default();
        let list = all.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        let output = |d: IMMDevice| -> Result<Output> {
            let id = id(&d)?;
            let name = d.OpenPropertyStore(STGM_READ)?.GetValue(&FRIENDLY_NAME)?.to_string();
            Ok(Output { on: id == now, id, name })
        };
        Ok((0..list.GetCount()?).filter_map(|i| list.Item(i).and_then(output).ok()).collect())
    }
}

/// Makes this output the default for everything. Windows documents no way to do so; this is what
/// its own sound panel uses, as in WinRust's common/src/audio.rs.
pub fn use_output(id: &str) -> Result<()> {
    const CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const POLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
    const SET_DEFAULT_ENDPOINT: usize = 13;
    type SetDefault = unsafe extern "system" fn(*mut c_void, PCWSTR, ERole) -> HRESULT;
    unsafe {
        let client: IUnknown = CoCreateInstance(&CLIENT, None, CLSCTX_ALL)?;
        let mut p = std::ptr::null_mut();
        client.query(&POLICY_CONFIG, &mut p).ok()?;
        let policy = IUnknown::from_raw(p);
        let methods = *(policy.as_raw() as *const *const *const c_void);
        let set: SetDefault = std::mem::transmute(*methods.add(SET_DEFAULT_ENDPOINT));
        let id = wide(id);
        [eConsole, eMultimedia, eCommunications].into_iter().try_for_each(|role| set(policy.as_raw(), id.p(), role).ok())
    }
}

/// Reads only. `cargo test -- --ignored --nocapture sound_and_link`
#[test]
#[ignore = "depends on this computer"]
fn sound_and_link_are_read_quickly() {
    super::shell::init_com();
    println!("{:?}, {} outputs", state(), outputs().map_or(0, |o| o.len()));
    let time = |name: &str, f: &dyn Fn()| {
        let t = std::time::Instant::now();
        (0..50).for_each(|_| f());
        println!("{name}: {:.2} ms", t.elapsed().as_secs_f64() * 20.0);
    };
    time("sound", &|| _ = state());
    time("link", &|| _ = super::link::now());
    println!("{:?}", super::link::now());
}

//! Shell namespace: launching, icons, installed apps, recents, and the Winlogon shell swap.
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use windows::core::{Interface, Result, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Storage::FileSystem::{SearchPathW, WIN32_FIND_DATAW};
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use super::gfx::Pixels;
use super::{from_wide, wide};

/// Call once on every thread that uses this module.
pub fn init_com() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    }
}

pub fn hidden(exe: &str) -> Command {
    let mut c = Command::new(exe);
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    c
}

// ---- launching ------------------------------------------------------------------------

/// Opens anything the shell can: exe, document, folder, URL, `shell:AppsFolder\<id>`.
pub fn open(target: &str, args: &[String]) -> std::result::Result<(), String> {
    if let Some(id) = target.strip_prefix(r"shell:AppsFolder\").filter(|id| id.contains('!')) {
        return activate(id);
    }
    let quoted: Vec<String> =
        args.iter().map(|a| if a.contains(' ') { format!("\"{a}\"") } else { a.clone() }).collect();
    let (file, params) = (wide(target), wide(&quoted.join(" ")));
    let dir = Path::new(target).parent().filter(|d| d.is_dir()).map(|d| wide(&d.to_string_lossy()));
    let r = unsafe {
        ShellExecuteW(
            None,
            None,
            file.p(),
            if args.is_empty() { PCWSTR::null() } else { params.p() },
            dir.as_ref().map_or(PCWSTR::null(), |d| d.p()),
            SW_SHOWNORMAL,
        )
    };
    // ShellExecute returns a fake HINSTANCE; values up to 32 are errors.
    if r.0 as usize > 32 {
        Ok(())
    } else {
        Err(format!("Could not open {target}"))
    }
}

/// Starts a packaged (Store) app by its id. Unlike opening its shell address, this also works
/// while Explorer is not the shell, and it reports failures.
fn activate(id: &str) -> std::result::Result<(), String> {
    unsafe {
        CoCreateInstance::<_, IApplicationActivationManager>(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)
            .and_then(|m| {
                // Lets the app's own process come to the front in our place.
                let _ = CoAllowSetForegroundWindow(&m, None);
                m.ActivateApplication(wide(id).p(), PCWSTR::null(), AO_NONE)
            })
            .map(|_| ())
            .map_err(|e| format!("Could not start the app: {}", e.message()))
    }
}

pub fn terminal(dir: &str) -> std::result::Result<(), String> {
    open("wt.exe", &["-d".into(), dir.into()]).or_else(|_| {
        Command::new("powershell.exe").current_dir(dir).spawn().map(|_| ()).map_err(|e| e.to_string())
    })
}

pub fn powertoys() -> std::result::Result<(), String> {
    if super::hook::send_powertoys_hotkey() {
        Ok(())
    } else {
        Err("Could not send Win+Alt+Space".into())
    }
}

/// Lets the user choose a picture. Without Explorer the dialog can stall, so it must have a
/// thread of its own and no owner, which would tie that window's input to it.
pub fn pick_image() -> Option<String> {
    use windows::core::w;
    let kinds = [Common::COMDLG_FILTERSPEC { pszName: w!("Pictures"), pszSpec: w!("*.jpg;*.jpeg;*.png;*.bmp;*.webp;*.tif;*.tiff") }];
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetFileTypes(&kinds).ok()?;
        d.SetTitle(w!("Choose a wallpaper")).ok()?;
        super::hook::nudge();
        d.Show(HWND::default()).ok()?;
        Some(take(d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?))
    }
}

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

/// The program behind a URL scheme or a bare executable name.
pub fn handler_exe(command: &str) -> Option<String> {
    let mut buf = [0u16; 1024];
    unsafe {
        if let Some((scheme, _)) = command.split_once("://") {
            let mut n = buf.len() as u32;
            let out = PWSTR(buf.as_mut_ptr());
            AssocQueryStringW(ASSOCF_IS_PROTOCOL, ASSOCSTR_EXECUTABLE, wide(scheme).p(), None, out, &mut n).ok().ok()?;
        } else if SearchPathW(None, wide(command).p(), windows::core::w!(".exe"), Some(&mut buf), None) == 0 {
            return None;
        }
    }
    Some(from_wide(&buf))
}

unsafe fn read_bitmap(bmp: HBITMAP) -> Option<Pixels> {
    let mut b = BITMAP::default();
    if GetObjectW(bmp, size_of::<BITMAP>() as i32, Some(&mut b as *mut _ as _)) == 0 {
        return None;
    }
    let (w, h) = (b.bmWidth, b.bmHeight.abs());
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
    let mut data = vec![0u8; (w * h * 4) as usize];
    let dc = GetDC(None);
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

/// Decodes an image file, scaled down to at most `max` on its longer side.
pub fn load_image(path: &str, max: u32) -> Option<Pixels> {
    let go = || -> Result<Pixels> {
        unsafe {
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let dec =
                wic.CreateDecoderFromFilename(wide(path).p(), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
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
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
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

// ---- installed apps -------------------------------------------------------------------

/// Every entry of the Start menu's app list as (display name, AppUserModelID).
pub fn installed_apps() -> Vec<(String, String)> {
    let go = || -> Result<Vec<(String, String)>> {
        let mut out = vec![];
        unsafe {
            let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
            let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
            loop {
                let mut one = [None];
                if items.Next(&mut one, None).is_err() {
                    break;
                }
                let [Some(item)] = one else { break };
                if let (Ok(name), Ok(id)) =
                    (item.GetDisplayName(SIGDN_NORMALDISPLAY), item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING))
                {
                    out.push((take(name), take(id)));
                }
            }
        }
        Ok(out)
    };
    go().unwrap_or_default()
}

unsafe fn take(p: PWSTR) -> String {
    let s = p.to_string().unwrap_or_default();
    CoTaskMemFree(Some(p.0 as _));
    s
}

/// (AppUserModelID, launches, last run as unix seconds) from Explorer's UserAssist counters.
pub fn app_usage() -> Vec<(String, u32, i64)> {
    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist\{CEBFF5CD-ACE2-4F4F-9178-9926F41749EA}\Count";
    let mut out = vec![];
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, wide(KEY).p(), 0, KEY_READ, &mut key).is_err() {
            return out;
        }
        for i in 0.. {
            let mut name = [0u16; 1024];
            let (mut nlen, mut data, mut dlen) = (name.len() as u32, [0u8; 256], 256u32);
            let r = RegEnumValueW(
                key,
                i,
                PWSTR(name.as_mut_ptr()),
                &mut nlen,
                None,
                None,
                Some(data.as_mut_ptr()),
                Some(&mut dlen),
            );
            if r == ERROR_NO_MORE_ITEMS || (r.is_err() && r != ERROR_MORE_DATA) {
                break;
            }
            if r.is_err() || dlen < 68 {
                continue;
            }
            let runs = u32::from_le_bytes(data[4..8].try_into().expect("4 bytes"));
            let ft = i64::from_le_bytes(data[60..68].try_into().expect("8 bytes"));
            let id = String::from_utf16_lossy(&name[..nlen as usize]).chars().map(rot13).collect();
            out.push((id, runs, if ft > 0 { ft / 10_000_000 - 11_644_473_600 } else { 0 }));
        }
        let _ = RegCloseKey(key);
    }
    out
}

fn rot13(c: char) -> char {
    match c {
        'a'..='m' | 'A'..='M' => (c as u8 + 13) as char,
        'n'..='z' | 'N'..='Z' => (c as u8 - 13) as char,
        _ => c,
    }
}

// ---- recents --------------------------------------------------------------------------

/// Recently opened files and folders, newest first, as (path, opened at unix seconds).
pub fn recent_files(max: usize) -> Vec<(String, i64)> {
    let Some(dir) = known_folder(&FOLDERID_Recent) else { return vec![] };
    let mut links: Vec<(PathBuf, i64)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "lnk"))
        .filter_map(|e| Some((e.path(), unix(e.metadata().ok()?.modified().ok()?))))
        .collect();
    links.sort_by_key(|l| -l.1);
    let mut out: Vec<(String, i64)> = vec![];
    for (link, at) in links.into_iter().take(max * 4) {
        let Some(path) = resolve_link(&link) else { continue };
        if !out.iter().any(|o| o.0.eq_ignore_ascii_case(&path)) && Path::new(&path).exists() {
            out.push((path, at));
            if out.len() == max {
                break;
            }
        }
    }
    out
}

fn resolve_link(link: &Path) -> Option<String> {
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let f: IPersistFile = l.cast().ok()?;
        f.Load(wide(&link.to_string_lossy()).p(), STGM_READ).ok()?;
        let mut buf = [0u16; 1024];
        l.GetPath(&mut buf, &mut WIN32_FIND_DATAW::default(), 0).ok()?;
        Some(from_wide(&buf)).filter(|s| !s.is_empty())
    }
}

pub fn unix(t: std::time::SystemTime) -> i64 {
    t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn known_folder(id: &windows::core::GUID) -> Option<PathBuf> {
    unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok().map(|p| take(p).into()) }
}

pub fn app_data() -> PathBuf {
    known_folder(&FOLDERID_RoamingAppData).unwrap_or_else(|| ".".into()).join("WinOrbit")
}

pub fn pictures() -> PathBuf {
    known_folder(&FOLDERID_Pictures).unwrap_or_else(|| PathBuf::from(home()))
}

pub fn home() -> String {
    known_folder(&FOLDERID_Profile).map_or_else(|| r"C:\".into(), |p| p.to_string_lossy().into_owned())
}

// ---- registry -------------------------------------------------------------------------

pub fn reg_string(sub: &str, name: &str) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut n = size_of_val(&buf) as u32;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(sub).p(),
            wide(name).p(),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as _),
            Some(&mut n),
        )
        .ok()
        .ok()?;
    }
    Some(from_wide(&buf))
}

fn reg_set(sub: &str, name: &str, ty: REG_VALUE_TYPE, data: &[u8]) -> std::result::Result<(), String> {
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            wide(sub).p(),
            wide(name).p(),
            ty.0,
            Some(data.as_ptr() as _),
            data.len() as u32,
        )
        .ok()
        .map_err(|e| format!("Registry write failed: {}", e.message()))
    }
}

pub fn reg_set_dword(sub: &str, name: &str, v: u32) -> std::result::Result<(), String> {
    reg_set(sub, name, REG_DWORD, &v.to_le_bytes())
}

/// Tells Explorer that this session's sign-in programs have already been started. The keys are
/// volatile, so they are gone after signing out.
pub fn mark_startup_done() {
    let mut session = 0;
    unsafe {
        let _ = ProcessIdToSessionId(std::process::id(), &mut session);
        for name in ["RunStuffHasBeenRun", "StartupHasBeenRun"] {
            let sub = format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\SessionInfo\{session}\{name}");
            let mut key = HKEY::default();
            let made = RegCreateKeyExW(
                HKEY_CURRENT_USER,
                wide(&sub).p(),
                0,
                None,
                REG_OPTION_VOLATILE,
                KEY_WRITE,
                None,
                &mut key,
                None,
            );
            if made.is_ok() {
                let _ = RegCloseKey(key);
            }
        }
    }
}

const WINLOGON: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Winlogon";

/// The per-user shell override. None means Windows starts Explorer.
pub fn user_shell() -> Option<String> {
    reg_string(WINLOGON, "Shell").filter(|s| !s.is_empty())
}

pub fn set_user_shell(value: Option<&str>) -> std::result::Result<(), String> {
    match value {
        Some(v) => {
            let bytes: Vec<u8> = v.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
            reg_set(WINLOGON, "Shell", REG_SZ, &bytes)
        }
        None => {
            let r = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(WINLOGON).p(), wide("Shell").p()) };
            if r.is_ok() || r == ERROR_FILE_NOT_FOUND {
                Ok(())
            } else {
                Err("Could not clear the Shell value".into())
            }
        }
    }
}

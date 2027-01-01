//! Windows settings and session control.
use orbit_core::command::PowerPlan;
use windows::Win32::Foundation::{BOOL, LPARAM, WPARAM};
use windows::Win32::System::Power::{SetSuspendState, SetThreadExecutionState, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED};
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::shell::{hidden, reg_set_dword};
use super::wide;

/// Nobody touches anything during a slideshow or a film. Counts as if somebody just had.
pub fn keep_display_on() {
    unsafe { SetThreadExecutionState(ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED) };
}

type Done = Result<String, String>;

pub fn power_plan(p: PowerPlan) -> Done {
    let (guid, name) = match p {
        PowerPlan::PowerSaver => ("a1841308-3541-4fab-bc81-f71556f20b4a", "Power saver"),
        PowerPlan::Balanced => ("381b4222-f694-41f0-9685-ff5bb260df2e", "Balanced"),
        PowerPlan::HighPerformance => ("8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c", "High performance"),
    };
    run("powercfg", &["/setactive", guid]).map(|_| format!("Power plan: {name}"))
}

pub fn dark_mode(on: bool) -> Done {
    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    for name in ["AppsUseLightTheme", "SystemUsesLightTheme"] {
        reg_set_dword(KEY, name, !on as u32)?;
    }
    // Without this broadcast running apps keep the old theme until they restart.
    let what = wide("ImmersiveColorSet");
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(what.p().0 as isize),
            SMTO_ABORTIFHUNG,
            200,
            None,
        );
    }
    Ok(format!("Windows {} mode", if on { "dark" } else { "light" }))
}

pub fn game_mode(on: bool) -> Done {
    reg_set_dword(r"Software\Microsoft\GameBar", "AutoGameModeEnabled", on as u32)?;
    Ok(format!("Game Mode {}", if on { "on" } else { "off" }))
}

/// Windows' own desktop wallpaper.
pub fn windows_wallpaper() -> Option<String> {
    let mut buf = [0u16; 1024];
    unsafe {
        SystemParametersInfoW(SPI_GETDESKWALLPAPER, buf.len() as u32, Some(buf.as_mut_ptr() as _), Default::default()).ok()?;
    }
    Some(super::from_wide(&buf)).filter(|s| !s.is_empty())
}

pub fn set_windows_wallpaper(path: &str) -> Done {
    let p = wide(path);
    let how = SPIF_UPDATEINIFILE | SPIF_SENDCHANGE;
    unsafe { SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, Some(p.p().0 as _), how) }
        .map(|_| "Windows wallpaper changed".into())
        .map_err(|e| format!("Windows did not accept the picture: {}", e.message()))
}

/// Without Explorer, Windows draws every minimised window as a small title bar on the desktop.
pub fn hide_minimized_stubs() {
    let mut m = MINIMIZEDMETRICS { cbSize: size_of::<MINIMIZEDMETRICS>() as u32, iArrange: MINIMIZEDMETRICS_ARRANGE(ARW_HIDE), ..Default::default() };
    unsafe {
        let _ = SystemParametersInfoW(SPI_SETMINIMIZEDMETRICS, m.cbSize, Some(&mut m as *mut _ as _), Default::default());
    }
}

pub fn lock() -> Done {
    unsafe { LockWorkStation() }.map(|_| "Locked".into()).map_err(|e| e.message())
}

pub fn sleep() -> Done {
    if unsafe { SetSuspendState(false, false, false) }.as_bool() {
        Ok("Sleeping".into())
    } else {
        Err("Windows refused to sleep".into())
    }
}

pub fn shut_down(restart: bool) -> Done {
    run("shutdown", &[if restart { "/r" } else { "/s" }, "/t", "0"]).map(|_| "Shutting down".into())
}

fn run(exe: &str, args: &[&str]) -> Result<(), String> {
    let out = hidden(exe).args(args).output().map_err(|e| format!("{exe}: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let msg = String::from_utf8_lossy(&out.stderr);
    Err(format!("{exe} failed: {}", msg.lines().next().unwrap_or("unknown error")))
}

/// Windows' "Animation effects" (Settings > Accessibility > Visual effects).
pub fn animations_on() -> bool {
    let mut on = BOOL(1);
    let how = SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0);
    let _ = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as _), how) };
    on.as_bool()
}

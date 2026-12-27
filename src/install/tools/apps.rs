use super::*;
use winrust_common::assoc::{PV_APP, PV_EXTS, PV_PROG};

pub(crate) fn st_install() -> Result<(), String> {
    let r = tool_install("rust-settings.exe", &st_dir(), Some("WinRust Settings")).and_then(|_| tool_install("rs-wallpaper.exe", &st_dir(), None));
    // the update ended a playing video wallpaper: start it again (it exits at once when none is chosen)
    let player = st_dir().join("rs-wallpaper.exe");
    if player.is_file() {
        let _ = winrust_common::launch::executable_args(&player, &[]);
    }
    // replacing the exe ended the night-light helper (same exe), and the filter then went away for good at the next game or
    // sleep. Only while it is on: a helper started with the filter off puts neutral colours over a calibrated screen.
    let exe = st_dir().join("rust-settings.exe");
    if exe.is_file() && reg_dword(r"HKCU\Software\WinRust\NightLight", "Kelvin").is_some_and(|k| k > 0) {
        let _ = winrust_common::launch::executable_args(&exe, &["--nightlight"]);
    }
    r
}

pub(crate) fn st_uninstall() -> Result<(), String> {
    i18n::proc::kill_exe(&st_dir().join("rs-wallpaper.exe"));
    soft("Windows Terminal", i18n::terminal::disable().map_err(|e| e.to_string()));
    let _ = run("reg", &["delete", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "/v", "WinRustWallpaper", "/f"]);
    tool_remove("rust-settings.exe", &st_dir(), Some("WinRust Settings")); // also ends the night-light helper (same exe)
    // what the night-light switch left for the user: its autostart value and its setting
    let _ = run("reg", &["delete", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "/v", "WinRustNightLight", "/f"]);
    let _ = run("reg", &["delete", r"HKCU\Software\WinRust\NightLight", "/f"]);
    // right-click menu entries turned off in Settings (data "WinRust") come back; the user's own blocks stay
    let blocked = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Shell Extensions\Blocked";
    if let Ok(list) = out("reg", &["query", blocked, "/f", "WinRust", "/d", "/e"]) {
        for id in list.lines().filter_map(|l| l.split_whitespace().next()).filter(|id| id.starts_with('{')) {
            let _ = run("reg", &["delete", blocked, "/v", id, "/f"]);
        }
    }
    Ok(())
}

pub(crate) fn ks_install() -> Result<(), String> {
    tool_install("rust-shortcuts.exe", &ks_dir(), Some("WinRust Shortcuts"))
}

pub(crate) fn ks_uninstall() -> Result<(), String> {
    tool_remove("rust-shortcuts.exe", &ks_dir(), Some("WinRust Shortcuts"));
    Ok(())
}

/// The map starts at sign-in and opens, or stays hidden if its options say so. After installing it only starts hidden, so
/// that the Win key and Alt+Tab find it running.
pub(crate) fn wo_install() -> Result<(), String> {
    let exe = wo_dir().join("winorbit.exe");
    // Alt+Tab over administrator windows: on from the start, and an update leaves it off when the user turned it off
    let keys = !exe.is_file() || wo_dir().join("winorbit-keys.exe").is_file();
    wo_stop_tiling();
    tool_install("winorbit.exe", &wo_dir(), Some("WinOrbit"))?;
    // the map starts it, if it is turned on there
    tool_install("orbit-wm.exe", &wo_dir(), None)?;
    if keys {
        soft("WinOrbit: Alt+Tab over administrator windows is off", wo_install_keys(&exe));
    }
    wo_autostart(&exe)?;
    let _ = winrust_common::launch::executable_args(&exe, &["--background"]);
    Ok(())
}

/// Installs the elevated key listener directly via Task Scheduler COM (no self-copy or hidden schtasks.exe inside winorbit.exe).
fn wo_install_keys(exe: &Path) -> Result<(), String> {
    let keys_exe = wo_dir().join("winorbit-keys.exe");
    let _ = crate::task::stop("WinOrbit keys");
    i18n::proc::kill_exe(&keys_exe);
    put(exe, &keys_exe)?;
    let sid = task_sid();
    let task = crate::task::Task {
        name: "WinOrbit keys",
        exe: &keys_exe,
        args: "--keys",
        user: Some(&sid),
        highest: true,
        when: crate::task::When::OnDemand,
        priority: crate::task::NORMAL,
    };
    if let Err(e) = task.register() {
        let _ = fs::remove_file(&keys_exe);
        return Err(e);
    }
    Ok(())
}

/// The tiling window manager puts all windows back before it ends. Killed, it would leave those of other workspaces hidden, as
/// its guard is the same exe and would be killed with it.
fn wo_stop_tiling() {
    let exe = wo_dir().join("orbit-wm.exe");
    if !exe.is_file() {
        return;
    }
    let _ = run(&exe.to_string_lossy(), &["--stop"]);
    for _ in 0..30 {
        if !i18n::proc::pids("orbit-wm.exe").iter().any(|&p| i18n::proc::exe_path(p).is_some_and(|e| e.eq_ignore_ascii_case(&exe.to_string_lossy()))) {
            break;
        }
        thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// A task starts right at sign-in; Windows holds back what is in the Run key. With high priority the map is ahead of what
/// starts together with it, and it goes back to normal a minute later (sys/priority.rs). With the user's normal rights, as the map
/// hands its own on to everything it opens. Never both, or the map would start twice.
fn wo_autostart(exe: &Path) -> Result<(), String> {
    use i18n::startup::{Scope, is_approved};
    // earlier versions used the Run key: turned off there (Settings > Apps > Startup), it stays there and off
    if is_approved(Scope::HkcuRun, WO_TASK) {
        let sid = task_sid();
        let when = crate::task::When::Logon;
        let task = crate::task::Task { name: WO_TASK, exe, args: "--sign-in", user: Some(&sid), highest: false, when, priority: crate::task::HIGH };
        match task.register() {
            Ok(()) => {
                let _ = run("reg", &["delete", RUN_KEY, "/v", WO_TASK, "/f"]);
                return Ok(());
            }
            Err(e) => soft("WinOrbit: starts a little later at sign-in", Err(e)),
        }
    }
    run("reg", &["add", RUN_KEY, "/v", WO_TASK, "/t", "REG_SZ", "/d", &format!("\"{}\" --sign-in", exe.display()), "/f"])
}

/// The task, and the value in the Run key before it.
const WO_TASK: &str = "WinOrbit";

pub(crate) fn wo_uninstall() -> Result<(), String> {
    let _ = run("reg", &["delete", RUN_KEY, "/v", WO_TASK, "/f"]);
    let _ = run("reg", &["delete", &i18n::startup::Scope::HkcuRun.approved_path(), "/v", WO_TASK, "/f"]);
    let _ = crate::task::delete(WO_TASK);
    // its helper for administrator windows, which it installs itself into the same folder
    let _ = crate::task::stop("WinOrbit keys");
    let _ = crate::task::delete("WinOrbit keys");
    i18n::proc::kill_exe(&wo_dir().join("winorbit-keys.exe"));
    // it may have hidden the Windows taskbar, and its own guard ends with it here
    let exe = wo_dir().join("winorbit.exe");
    i18n::proc::kill_exe(&exe);
    wo_stop_tiling();
    i18n::proc::kill_exe(&wo_dir().join("orbit-wm.exe"));
    let _ = run(&exe.to_string_lossy(), &["--show-taskbar"]);
    tool_remove("winorbit.exe", &wo_dir(), Some("WinOrbit"));
    Ok(())
}

/// rust-explorer as a plain file manager next to the Windows taskbar (#196): nothing replaced, no topbar needed.
/// The copy has its own name: installing or removing it must not end the rust-explorer that is the shell.
pub(crate) fn files_dir() -> PathBuf {
    program_files().join("winrust-files")
}

pub(crate) const FILES_EXE: &str = "rs-files.exe";

pub(crate) fn files_install() -> Result<(), String> {
    with_payload(&["rust-explorer.exe"], |d| {
        let dst = files_dir().join(FILES_EXE);
        i18n::proc::kill_exe(&dst);
        fs::create_dir_all(files_dir()).map_err(|e| e.to_string())?;
        put(&d.join("rust-explorer.exe"), &dst)?;
        soft("WinRust Explorer", shortcut(&start_lnk("WinRust Explorer"), &dst, ""));
        Ok(())
    })
}

pub(crate) fn files_uninstall() -> Result<(), String> {
    tool_remove(FILES_EXE, &files_dir(), Some("WinRust Explorer"));
    Ok(())
}

/// Also moves an old install out of the real WizTree's folder: the shortcut then points at the new place.
pub(crate) fn wz_install() -> Result<(), String> {
    tool_install("wiztree.exe", &wz_dir(), Some("WinRust Disk"))?;
    wz_drop_old();
    Ok(())
}

pub(crate) fn wz_uninstall() -> Result<(), String> {
    tool_remove("wiztree.exe", &wz_dir(), Some("WinRust Disk"));
    wz_drop_old();
    Ok(())
}

/// "Open with" entry and a Default apps entry; the default itself stays the user's choice (Windows does not allow setting it from code).
pub(crate) fn pv_install() -> Result<(), String> {
    tool_install("photoview.exe", &pv_dir(), Some("Photo viewer"))?;
    let exe = pv_dir().join("photoview.exe").display().to_string().replace('\\', r"\\");
    let mut reg = format!(
        "Windows Registry Editor Version 5.00\r\n\r\n[HKEY_LOCAL_MACHINE\\SOFTWARE\\Classes\\{PV_PROG}]\r\n@=\"Picture\"\r\n\r\n[HKEY_LOCAL_MACHINE\\SOFTWARE\\Classes\\{PV_PROG}\\shell\\open\\command]\r\n@=\"\\\"{exe}\\\" \\\"%1\\\"\"\r\n\r\n\
         [HKEY_LOCAL_MACHINE\\SOFTWARE\\WinRust\\PhotoView\\Capabilities]\r\n\"ApplicationName\"=\"{PV_APP}\"\r\n\"ApplicationDescription\"=\"Fast picture viewer\"\r\n\r\n[HKEY_LOCAL_MACHINE\\SOFTWARE\\WinRust\\PhotoView\\Capabilities\\FileAssociations]\r\n"
    );
    for e in PV_EXTS {
        reg += &format!("\".{e}\"=\"{PV_PROG}\"\r\n");
    }
    reg += &format!("\r\n[HKEY_LOCAL_MACHINE\\SOFTWARE\\RegisteredApplications]\r\n\"{PV_APP}\"=\"SOFTWARE\\\\WinRust\\\\PhotoView\\\\Capabilities\"\r\n");
    for e in PV_EXTS {
        reg += &format!("\r\n[HKEY_LOCAL_MACHINE\\SOFTWARE\\Classes\\.{e}\\OpenWithProgids]\r\n\"{PV_PROG}\"=hex(0):\r\n");
    }
    // the .reg lives in Program Files (admin-only), not %TEMP%
    let f = pv_dir().join("register.reg");
    fs::write(&f, reg).map_err(|e| format!("{}: {e}", f.display()))?;
    let r = run("reg", &["import", &f.display().to_string()]);
    let _ = fs::remove_file(&f);
    r
}

pub(crate) fn pv_uninstall() -> Result<(), String> {
    for e in PV_EXTS {
        let _ = run("reg", &["delete", &format!(r"HKLM\SOFTWARE\Classes\.{e}\OpenWithProgids"), "/v", PV_PROG, "/f"]);
    }
    let _ = run("reg", &["delete", r"HKLM\SOFTWARE\RegisteredApplications", "/v", PV_APP, "/f"]);
    let _ = run("reg", &["delete", &format!(r"HKLM\SOFTWARE\Classes\{PV_PROG}"), "/f"]);
    let _ = run("reg", &["delete", r"HKLM\SOFTWARE\WinRust\PhotoView", "/f"]);
    tool_remove("photoview.exe", &pv_dir(), Some("Photo viewer"));
    Ok(())
}

/// Installing = applying: debloat.exe --apply writes an undo file first, uninstalling plays it back.
pub(crate) fn db_install() -> Result<(), String> {
    tool_install("debloat.exe", &db_dir(), None)?;
    out(&db_dir().join("debloat.exe").display().to_string(), &["--apply"]).map(|_| ())
}

pub(crate) fn db_uninstall() -> Result<(), String> {
    let exe = db_dir().join("debloat.exe");
    if exe.is_file() {
        out(&exe.display().to_string(), &["--undo"])?; // on failure the exe and the undo file stay, so it can be repeated
    }
    tool_remove("debloat.exe", &db_dir(), None);
    Ok(())
}

/// Installing = removing: purge.exe --apply deletes the bundled apps and telemetry tasks FOR GOOD. Uninstalling only deletes
/// purge.exe itself; there is nothing to put back. OneDrive, Edge and the apps in everyday use are not part of it (`purge.exe --apply --onedrive --edge --all`).
pub(crate) fn pu_install() -> Result<(), String> {
    let update = pu_dir().join("purge.exe").is_file();
    tool_install("purge.exe", &pu_dir(), None)?;
    // an update only replaces the exe: removing apps again would take the ones the person has reinstalled since
    if !update {
        // Windows refuses some apps on some builds (#296). What is gone is gone: a rollback would only take purge.exe away
        soft("purge", out(&pu_dir().join("purge.exe").display().to_string(), &["--apply"]).map(|_| ()));
    }
    Ok(())
}

pub(crate) fn pu_uninstall() -> Result<(), String> {
    tool_remove("purge.exe", &pu_dir(), None);
    Ok(())
}

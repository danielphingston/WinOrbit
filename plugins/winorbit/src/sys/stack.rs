//! Where the threads of a stuck program are. Runs in a process of its own, because walking
//! the stack of a thread that holds the heap lock would freeze the walker as well.
//! Only on x64: the registers to start from have other names elsewhere.
#[cfg(target_arch = "x86_64")]
use std::ffi::c_void;

use windows::Win32::Foundation::*;
use windows::Win32::System::Diagnostics::Debug::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
#[cfg(target_arch = "x86_64")]
use windows::Win32::System::SystemInformation::IMAGE_FILE_MACHINE_AMD64;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::{GetGUIThreadInfo, GUITHREADINFO};

#[cfg(target_arch = "x86_64")]
unsafe extern "system" fn table(p: HANDLE, at: u64) -> *mut c_void {
    SymFunctionTableAccess64(p, at)
}

#[cfg(target_arch = "x86_64")]
unsafe extern "system" fn module(p: HANDLE, at: u64) -> u64 {
    SymGetModuleBase64(p, at)
}

/// The register block must be 16-byte aligned.
#[cfg(target_arch = "x86_64")]
#[repr(align(16))]
struct Registers(CONTEXT);

/// One line per thread that has windows, innermost call first.
pub fn of(pid: u32) -> Result<Vec<String>, String> {
    unsafe { walk(pid) }.map_err(|e| e.message())
}

unsafe fn walk(pid: u32) -> windows::core::Result<Vec<String>> {
    let p = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, false, pid)?;
    SymSetOptions(SYMOPT_UNDNAME | SYMOPT_DEFERRED_LOADS | SYMOPT_FAIL_CRITICAL_ERRORS);
    SymInitializeW(p, None, true)?;
    let mut out = vec![];
    let all = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0)?;
    let mut t = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..Default::default() };
    let mut more = Thread32First(all, &mut t).is_ok();
    while more {
        let mut gui = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        if t.th32OwnerProcessID == pid && GetGUIThreadInfo(t.th32ThreadID, &mut gui).is_ok() {
            let access = THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION;
            if let Ok(h) = OpenThread(access, false, t.th32ThreadID) {
                let calls = thread(p, h);
                out.push(format!("thread {}: {}", t.th32ThreadID, calls.join(" < ")));
                let _ = CloseHandle(h);
            }
        }
        more = Thread32Next(all, &mut t).is_ok();
    }
    let _ = CloseHandle(all);
    let _ = SymCleanup(p);
    let _ = CloseHandle(p);
    Ok(out)
}

#[cfg(not(target_arch = "x86_64"))]
unsafe fn thread(_: HANDLE, _: HANDLE) -> Vec<String> {
    vec!["(calls are only known on x64)".into()]
}

#[cfg(target_arch = "x86_64")]
unsafe fn thread(p: HANDLE, h: HANDLE) -> Vec<String> {
    let mut calls = vec![];
    let mut regs = Registers(CONTEXT { ContextFlags: CONTEXT_FULL_AMD64, ..Default::default() });
    if SuspendThread(h) == u32::MAX {
        return calls;
    }
    if GetThreadContext(h, &mut regs.0).is_ok() {
        let at = |a: u64| ADDRESS64 { Offset: a, Segment: 0, Mode: AddrModeFlat };
        let c = &regs.0;
        let (pc, sp, fp) = (at(c.Rip), at(c.Rsp), at(c.Rbp));
        let mut f = STACKFRAME64 { AddrPC: pc, AddrStack: sp, AddrFrame: fp, ..Default::default() };
        let cpu = IMAGE_FILE_MACHINE_AMD64.0 as u32;
        let regs = &mut regs.0 as *mut _ as *mut c_void;
        while calls.len() < 40 && StackWalk64(cpu, p, h, &mut f, regs, None, Some(table), Some(module), None).as_bool() {
            if f.AddrPC.Offset == 0 {
                break;
            }
            calls.push(name(p, f.AddrPC.Offset));
        }
    }
    ResumeThread(h);
    calls
}

#[cfg(target_arch = "x86_64")]
unsafe fn name(p: HANDLE, at: u64) -> String {
    let mut m = IMAGEHLP_MODULEW64 { SizeOfStruct: size_of::<IMAGEHLP_MODULEW64>() as u32, ..Default::default() };
    let lib = match SymGetModuleInfoW64(p, at, &mut m) {
        Ok(()) => super::from_wide(&m.ModuleName),
        Err(_) => "?".into(),
    };
    #[repr(C)]
    struct Named(SYMBOL_INFOW, [u16; 256]);
    let mut s = Named(Default::default(), [0; 256]);
    s.0.SizeOfStruct = size_of::<SYMBOL_INFOW>() as u32;
    s.0.MaxNameLen = 256;
    let mut off = 0u64;
    if SymFromAddrW(p, at, Some(&mut off), &mut s.0).is_err() {
        return format!("{lib}+{:#x}", at - m.BaseOfImage);
    }
    let text = std::slice::from_raw_parts(s.0.Name.as_ptr(), s.0.NameLen as usize);
    format!("{lib}!{}+{off:#x}", String::from_utf16_lossy(text))
}

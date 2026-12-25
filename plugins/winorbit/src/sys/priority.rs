//! The high priority the sign-in task starts us with.
use std::time::Duration;

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::*;

/// Among everything that starts at sign-in the map comes first. After `time` it must not take
/// time from others any more, least of all from games. What it opens never inherits this.
pub fn normal_after(time: Duration) {
    unsafe {
        if GetPriorityClass(GetCurrentProcess()) != HIGH_PRIORITY_CLASS.0 {
            return;
        }
        let main = GetCurrentThreadId();
        std::thread::spawn(move || {
            std::thread::sleep(time);
            let _ = SetPriorityClass(GetCurrentProcess(), NORMAL_PRIORITY_CLASS);
            // The task raises the first thread on top of that.
            if let Ok(t) = OpenThread(THREAD_SET_INFORMATION, false, main) {
                let _ = SetThreadPriority(t, THREAD_PRIORITY_NORMAL);
                let _ = CloseHandle(t);
            }
        });
    }
}

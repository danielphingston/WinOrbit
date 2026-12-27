//! What a frame costs.
use std::time::Instant;

use windows::Win32::System::Threading::GetCurrentThread;
use windows::Win32::System::WindowsProgramming::QueryThreadCycleTime;

/// CPU cycles used by this thread. Unlike wall time this leaves out waiting for the GPU.
pub fn cycles() -> u64 {
    let mut c = 0;
    unsafe {
        let _ = QueryThreadCycleTime(GetCurrentThread(), &mut c);
    }
    c
}

pub fn cycles_per_ms() -> f64 {
    let (t, c) = (Instant::now(), cycles());
    while t.elapsed().as_millis() < 50 {}
    (cycles() - c) as f64 / 50.0
}

use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

use sysinfo::{Disks, Networks, ProcessRefreshKind, ProcessesToUpdate, System};
use windows::core::{s, w};
use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

use crate::sys::audio::{self, Sound};
use crate::sys::link::{self, Link};
use crate::sys::{shell, windows as wins};

pub const HISTORY: usize = 120;

#[derive(Clone, Default)]
pub struct Telemetry {
    pub cpu: f32,
    pub cores: Vec<f32>,
    pub ram: (u64, u64),
    pub gpu: Option<Gpu>,
    /// Bytes per second, (down, up).
    pub net: (f64, f64),
    pub disks: Vec<Disk>,
    /// Percent charged and whether mains is connected; None on desktops.
    pub battery: Option<(u8, bool)>,
    pub sound: Option<Sound>,
    pub link: Link,
    pub uptime: u64,
    /// Grouped by executable, busiest first.
    pub procs: Vec<Proc>,
    pub hist: History,
    /// A game or a film has the whole screen. Nothing is measured meanwhile.
    pub game: bool,
}

#[derive(Clone, Default)]
pub struct History {
    pub cpu: VecDeque<f32>,
    pub gpu: VecDeque<f32>,
    pub net: VecDeque<f32>,
}

#[derive(Clone)]
pub struct Gpu {
    pub name: String,
    pub load: f32,
    pub temp: u32,
    pub vram: (u64, u64),
    pub watts: f32,
}

#[derive(Clone)]
pub struct Disk {
    pub name: String,
    pub free: u64,
    pub total: u64,
}

#[derive(Clone)]
pub struct Proc {
    /// Lower-case executable name, e.g. "code.exe".
    pub exe: String,
    /// Percent of the whole machine.
    pub cpu: f32,
    pub mem: u64,
    pub count: usize,
}

impl Telemetry {
    pub fn proc_for(&self, exe_path: &str) -> Option<&Proc> {
        let name = exe_path.rsplit('\\').next()?;
        self.procs.iter().find(|p| p.exe.eq_ignore_ascii_case(name))
    }
}

/// Starts the sampler. While `visible` is false it only keeps the cheap histories going and
/// never enumerates processes. While a full-screen program is in front as well it rests.
pub fn spawn(visible: Arc<AtomicBool>, send: impl Fn(Arc<Telemetry>) + Send + 'static) -> std::thread::Thread {
    let run = move || {
        shell::init_com();
        let mut sys = System::new();
        let mut nets = Networks::new_with_refreshed_list();
        let mut disks = Disks::new_with_refreshed_list();
        let nvml = Nvml::load();
        let mut t = Telemetry::default();
        let (mut last, mut last_procs, mut last_disks) = (Instant::now(), None::<Instant>, Instant::now());
        t.disks = disk_list(&disks);
        loop {
            let shown = visible.load(Relaxed);
            let game = !shown && wins::full_screen_in_front();
            if game != t.game {
                t.game = game;
                if game {
                    send(Arc::new(t.clone()));
                }
            }
            if game {
                std::thread::park_timeout(Duration::from_secs(3));
                continue;
            }
            sys.refresh_cpu_usage();
            sys.refresh_memory();
            nets.refresh(false);
            let dt = last.elapsed().as_secs_f64().max(0.05);
            last = Instant::now();
            t.cpu = sys.global_cpu_usage();
            t.cores = sys.cpus().iter().map(|c| c.cpu_usage()).collect();
            t.ram = (sys.used_memory(), sys.total_memory());
            let (down, up) = nets.iter().fold((0, 0), |a, (_, n)| (a.0 + n.received(), a.1 + n.transmitted()));
            t.net = (down as f64 / dt, up as f64 / dt);
            t.gpu = nvml.as_ref().and_then(Nvml::read);
            t.battery = battery();
            if shown {
                t.sound = audio::state().ok();
            }
            t.uptime = System::uptime();
            push(&mut t.hist.cpu, t.cpu / 100.0);
            if let Some(g) = &t.gpu {
                push(&mut t.hist.gpu, g.load / 100.0);
            }
            push(&mut t.hist.net, t.net.0 as f32);
            if last_disks.elapsed() > Duration::from_secs(20) {
                disks.refresh(true);
                t.disks = disk_list(&disks);
                last_disks = Instant::now();
            }
            if shown && last_procs.is_none_or(|l| l.elapsed() > Duration::from_millis(1900)) {
                sys.refresh_processes_specifics(
                    ProcessesToUpdate::All,
                    true,
                    ProcessRefreshKind::nothing().with_cpu().with_memory(),
                );
                t.procs = processes(&sys);
                t.link = link::now();
                last_procs = Some(Instant::now());
            } else if !shown && !t.procs.is_empty() {
                t.procs.clear();
                t.procs.shrink_to_fit();
                last_procs = None; // measured at once when the map opens again
            }
            send(Arc::new(t.clone()));
            std::thread::park_timeout(Duration::from_millis(if shown { 1000 } else { 3000 }));
        }
    };
    std::thread::Builder::new().name("telemetry".into()).spawn(run).expect("spawn telemetry").thread().clone()
}

fn push(h: &mut VecDeque<f32>, v: f32) {
    if h.len() == HISTORY {
        h.pop_front();
    }
    h.push_back(v);
}

fn disk_list(d: &Disks) -> Vec<Disk> {
    d.iter()
        .filter(|d| d.total_space() > 0)
        .map(|d| Disk {
            name: d.mount_point().to_string_lossy().trim_end_matches('\\').into(),
            free: d.available_space(),
            total: d.total_space(),
        })
        .collect()
}

fn processes(sys: &System) -> Vec<Proc> {
    let n = sys.cpus().len().max(1) as f32;
    let mut by: HashMap<String, Proc> = HashMap::new();
    for (pid, p) in sys.processes() {
        let exe = p.name().to_string_lossy().to_lowercase();
        // The idle process reports the unused share of the machine, and compressed memory
        // belongs to other processes.
        if pid.as_u32() == 0 || exe.is_empty() || exe == "memory compression" {
            continue;
        }
        let e = by.entry(exe.clone()).or_insert(Proc { exe, cpu: 0.0, mem: 0, count: 0 });
        e.cpu += p.cpu_usage() / n;
        e.mem += p.memory();
        e.count += 1;
    }
    let mut v: Vec<Proc> = by.into_values().collect();
    v.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.mem.cmp(&a.mem)));
    v
}

fn battery() -> Option<(u8, bool)> {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s).ok()? };
    const NO_BATTERY: u8 = 128;
    (s.BatteryFlag & NO_BATTERY == 0 && s.BatteryLifePercent <= 100).then_some((s.BatteryLifePercent, s.ACLineStatus == 1))
}

type FarProc = unsafe extern "system" fn() -> isize;
type NvmlUtil = extern "C" fn(*mut c_void, *mut [u32; 2]) -> i32;
type NvmlMem = extern "C" fn(*mut c_void, *mut [u64; 3]) -> i32;
type NvmlPower = extern "C" fn(*mut c_void, *mut u32) -> i32;
type NvmlTemp = extern "C" fn(*mut c_void, u32, *mut u32) -> i32;

/// NVIDIA's management library, called in-process. (The first prototype started nvidia-smi.exe every 10 s.)
struct Nvml {
    lib: HMODULE,
    shutdown: Option<extern "C" fn() -> i32>,
    dev: *mut c_void,
    name: String,
    util: NvmlUtil,
    mem: NvmlMem,
    power: Option<NvmlPower>,
    temp: NvmlTemp,
}

impl Drop for Nvml {
    fn drop(&mut self) {
        if let Some(f) = self.shutdown {
            let _ = f();
        }
        let _ = unsafe { FreeLibrary(self.lib) };
    }
}

impl Nvml {
    fn load() -> Option<Nvml> {
        unsafe {
            struct Guard(HMODULE, Option<extern "C" fn() -> i32>);
            impl Drop for Guard {
                fn drop(&mut self) {
                    if let Some(f) = self.1 { let _ = f(); }
                    if !self.0.is_invalid() { let _ = unsafe { FreeLibrary(self.0) }; }
                }
            }
            let lib = LoadLibraryExW(w!("nvml.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            let mut guard = Guard(lib, None);
            let init: extern "C" fn() -> i32 = std::mem::transmute(GetProcAddress(lib, s!("nvmlInit_v2"))?);
            if init() != 0 {
                return None;
            }
            let shutdown = GetProcAddress(lib, s!("nvmlShutdown")).map(|p| std::mem::transmute::<FarProc, extern "C" fn() -> i32>(p));
            guard.1 = shutdown;
            let get: extern "C" fn(u32, *mut *mut c_void) -> i32 =
                std::mem::transmute(GetProcAddress(lib, s!("nvmlDeviceGetHandleByIndex_v2"))?);
            let mut dev = std::ptr::null_mut();
            if get(0, &mut dev) != 0 {
                return None;
            }
            let get_name: extern "C" fn(*mut c_void, *mut u8, u32) -> i32 =
                std::mem::transmute(GetProcAddress(lib, s!("nvmlDeviceGetName"))?);
            let mut buf = [0u8; 96];
            get_name(dev, buf.as_mut_ptr(), buf.len() as u32);
            let n = buf.iter().position(|&b| b == 0).unwrap_or(0);
            let name = String::from_utf8_lossy(&buf[..n]).replace("NVIDIA ", "");
            let util = std::mem::transmute::<FarProc, NvmlUtil>(GetProcAddress(lib, s!("nvmlDeviceGetUtilizationRates"))?);
            let mem = std::mem::transmute::<FarProc, NvmlMem>(GetProcAddress(lib, s!("nvmlDeviceGetMemoryInfo"))?);
            let power = GetProcAddress(lib, s!("nvmlDeviceGetPowerUsage")).map(|p| std::mem::transmute::<FarProc, NvmlPower>(p));
            let temp = std::mem::transmute::<FarProc, NvmlTemp>(GetProcAddress(lib, s!("nvmlDeviceGetTemperature"))?);
            std::mem::forget(guard);
            Some(Nvml { lib, shutdown, dev, name, util, mem, power, temp })
        }
    }

    fn read(&self) -> Option<Gpu> {
        let mut util = [0u32; 2];
        if (self.util)(self.dev, &mut util) != 0 {
            return None;
        }
        let mut mem = [0u64; 3];
        if (self.mem)(self.dev, &mut mem) != 0 {
            return None;
        }
        let mut milliwatts = 0u32;
        if let Some(f) = self.power {
            if f(self.dev, &mut milliwatts) != 0 {
                milliwatts = 0;
            }
        }
        let mut temp = 0u32;
        (self.temp)(self.dev, 0, &mut temp);
        Some(Gpu {
            name: self.name.clone(),
            load: util[0] as f32,
            temp,
            vram: (mem[2], mem[0]),
            watts: milliwatts as f32 / 1000.0,
        })
    }
}

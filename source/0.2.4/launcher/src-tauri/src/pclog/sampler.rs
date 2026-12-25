//! Reads the numbers from Windows and the NVIDIA driver.
use std::{collections::HashMap, ffi::c_void, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};

use super::*;

type Pid = u32;

#[link(name = "ntdll.dll", kind = "raw-dylib", modifiers = "+verbatim")]
unsafe extern "system" {
    fn NtQuerySystemInformation(class: i32, buffer: *mut c_void, length: u32, needed: *mut u32) -> i32;
}

#[link(name = "pdh.dll", kind = "raw-dylib", modifiers = "+verbatim")]
unsafe extern "system" {
    fn PdhOpenQueryW(source: *const u16, user: usize, query: *mut isize) -> u32;
    fn PdhAddEnglishCounterW(query: isize, path: *const u16, user: usize, counter: *mut isize) -> u32;
    fn PdhCollectQueryData(query: isize) -> u32;
    fn PdhGetFormattedCounterArrayW(counter: isize, format: u32, size: *mut u32, count: *mut u32, items: *mut c_void) -> u32;
    fn PdhCloseQuery(query: isize) -> u32;
}

#[link(name = "powrprof.dll", kind = "raw-dylib", modifiers = "+verbatim")]
unsafe extern "system" {
    fn PowerGetActiveScheme(key: *const c_void, scheme: *mut *mut windows::core::GUID) -> u32;
    fn PowerReadFriendlyName(
        key: *const c_void, scheme: *const windows::core::GUID, group: *const c_void, setting: *const c_void,
        name: *mut u8, size: *mut u32,
    ) -> u32;
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

// ---- processes ---------------------------------------------------------------

#[derive(Clone, Default)]
struct Process {
    name: String,
    /// 100 ns of processor time.
    time: u64,
    private: u64,
    threads: u32,
    hard_faults: u32,
    read: u64,
    written: u64,
    created: i64,
}

fn system_information(class: i32, buffer: &mut Vec<u64>) -> Option<usize> {
    for _ in 0..8 {
        let mut needed = 0;
        let bytes = (buffer.len() * 8) as u32;
        // SAFETY: the buffer is writable for the length given, and aligned for these records.
        let status = unsafe { NtQuerySystemInformation(class, buffer.as_mut_ptr().cast(), bytes, &mut needed) };
        if status >= 0 {
            return Some((needed as usize).min(buffer.len() * 8));
        }
        if status != 0xC000_0004_u32 as i32 {
            return None;
        }
        buffer.resize((needed as usize + (64 << 10)) / 8 + 1, 0);
    }
    None
}

/// Every process by its id, from one call.
fn processes(buffer: &mut Vec<u64>) -> HashMap<Pid, Process> {
    let mut all = HashMap::new();
    let Some(length) = system_information(5, buffer) else { return all };
    let base = buffer.as_ptr().cast::<u8>();
    let mut at = 0usize;
    // The fixed part of SYSTEM_PROCESS_INFORMATION on 64-bit Windows.
    while at + 256 <= length {
        // SAFETY: `at + 256` is inside the filled buffer; reads need no alignment.
        let (u32_at, u64_at) = unsafe {
            let record = base.add(at);
            (
                move |offset: usize| record.add(offset).cast::<u32>().read_unaligned(),
                move |offset: usize| record.add(offset).cast::<u64>().read_unaligned(),
            )
        };
        let id = u64_at(80) as Pid;
        let chars = (u32_at(56) & 0xffff) as usize / 2;
        let text = u64_at(64) as usize;
        let start = base as usize;
        // The name lies in the same buffer.
        let name = if chars > 0 && text >= start && text + chars * 2 <= start + length {
            // SAFETY: checked to be inside the buffer just above.
            let units: Vec<u16> = (0..chars).map(|i| unsafe { (text as *const u16).add(i).read_unaligned() }).collect();
            String::from_utf16_lossy(&units)
        } else {
            String::new()
        };
        if id != 0 {
            let name = name.strip_suffix(".exe").or_else(|| name.strip_suffix(".EXE")).unwrap_or(&name).to_owned();
            all.insert(id, Process {
                name: if id == 4 { "Windows".into() } else { name },
                time: u64_at(40) + u64_at(48),
                private: u64_at(200),
                threads: u32_at(4),
                hard_faults: u32_at(16),
                read: u64_at(232),
                written: u64_at(240),
                created: u64_at(32) as i64,
            });
        }
        match u32_at(0) as usize {
            0 => break,
            next => at += next,
        }
    }
    all
}

/// Of each logical processor: idle, all (kernel holds idle too), interrupts; 100 ns.
fn threads() -> Vec<[u64; 3]> {
    // SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION: idle, kernel, user, dpc, interrupt, count.
    // Windows refuses a length that is not a whole number of these, so the
    // buffer is not shared with anything that would resize it.
    const RECORD: usize = 6;
    let mut buffer = [0u64; RECORD * 64];
    let mut needed = 0;
    // SAFETY: the buffer is writable for the length given, and aligned for these records.
    let status = unsafe { NtQuerySystemInformation(8, buffer.as_mut_ptr().cast(), size_of_val(&buffer) as u32, &mut needed) };
    if status < 0 {
        return Vec::new();
    }
    let filled = (needed as usize / 8).min(buffer.len());
    buffer[..filled].chunks_exact(RECORD).map(|c| [c[0], c[1] + c[2], c[3] + c[4]]).collect()
}

/// The time all threads of the processor had, 100 ns, and whether it was
/// measured. Without a measurement: what the clock says.
fn whole_time(shares: &[[f32; 3]], passed: f32) -> (f32, bool) {
    let all: f32 = shares.iter().map(|s| s[2]).sum();
    if all > 1e4 {
        return (all, true);
    }
    let count = std::thread::available_parallelism().map_or(1, |n| n.get());
    (passed * 1e7 * count as f32, false)
}

// ---- performance counters ----------------------------------------------------

struct Counters {
    query: isize,
}

impl Counters {
    fn open() -> Option<Self> {
        let mut query = 0;
        // SAFETY: a live data source, no user data, and a place for the handle.
        (unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) } == 0).then_some(Self { query })
    }

    fn add(&self, path: &str) -> Option<isize> {
        let mut counter = 0;
        // SAFETY: an open query and a terminated path.
        (unsafe { PdhAddEnglishCounterW(self.query, wide(path).as_ptr(), 0, &mut counter) } == 0).then_some(counter)
    }

    fn collect(&self) {
        // SAFETY: an open query.
        unsafe { PdhCollectQueryData(self.query) };
    }

    /// The value of each instance. Nothing until two collections are in.
    fn values(&self, counter: Option<isize>, buffer: &mut Vec<u64>) -> Vec<(String, f64)> {
        #[repr(C)]
        struct Item {
            name: *const u16,
            status: u32,
            value: f64,
        }
        const DOUBLE_UNCAPPED: u32 = 0x200 | 0x8000;
        let Some(counter) = counter else { return Vec::new() };
        for _ in 0..4 {
            let (mut size, mut count) = ((buffer.len() * 8) as u32, 0);
            // SAFETY: the buffer is writable for the size given and aligned for the items.
            let status = unsafe {
                PdhGetFormattedCounterArrayW(counter, DOUBLE_UNCAPPED, &mut size, &mut count, buffer.as_mut_ptr().cast())
            };
            if status == 0x8000_07D2 {
                buffer.resize(size as usize / 8 + 512, 0);
                continue;
            }
            if status != 0 {
                return Vec::new();
            }
            // SAFETY: PDH wrote `count` items to the start of the buffer.
            let items = unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<Item>(), count as usize) };
            return items
                .iter()
                .filter(|item| item.status <= 1 && !item.name.is_null())
                // SAFETY: each name is a terminated string in the same buffer.
                .map(|item| (unsafe { windows::core::PCWSTR(item.name).to_string() }.unwrap_or_default(), item.value))
                .collect();
        }
        Vec::new()
    }
}

impl Drop for Counters {
    fn drop(&mut self) {
        // SAFETY: closes the query and its counters once.
        unsafe { PdhCloseQuery(self.query) };
    }
}

// ---- graphics card -----------------------------------------------------------

type Device = *mut c_void;

/// NVIDIA's own monitoring library, part of the driver.
struct Nvml {
    device: Device,
    load: unsafe extern "C" fn(Device, *mut [u32; 2]) -> i32,
    memory: unsafe extern "C" fn(Device, *mut [u64; 3]) -> i32,
    temperature: unsafe extern "C" fn(Device, i32, *mut u32) -> i32,
    clock: unsafe extern "C" fn(Device, i32, *mut u32) -> i32,
    power: unsafe extern "C" fn(Device, *mut u32) -> i32,
    limit: unsafe extern "C" fn(Device, *mut u32) -> i32,
    fan: unsafe extern "C" fn(Device, *mut u32) -> i32,
    slowed: unsafe extern "C" fn(Device, *mut u64) -> i32,
    encoder: unsafe extern "C" fn(Device, *mut u32, *mut u32) -> i32,
    decoder: unsafe extern "C" fn(Device, *mut u32, *mut u32) -> i32,
}

impl Nvml {
    fn load() -> Option<Self> {
        use windows::{
            Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
            core::{PCSTR, PCWSTR},
        };
        // SAFETY: only the driver's own copy in System32 is loaded; it stays loaded.
        let module = unsafe { LoadLibraryExW(PCWSTR(wide("nvml.dll").as_ptr()), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }.ok()?;
        macro_rules! function {
            ($name:literal) => {
                // SAFETY: the documented signature of this function, which the field's type gives.
                unsafe { std::mem::transmute(GetProcAddress(module, PCSTR(concat!($name, "\0").as_ptr()))?) }
            };
        }
        let init: unsafe extern "C" fn() -> i32 = function!("nvmlInit_v2");
        let first: unsafe extern "C" fn(u32, *mut Device) -> i32 = function!("nvmlDeviceGetHandleByIndex_v2");
        let mut device = std::ptr::null_mut();
        // SAFETY: documented calls, in order, with a place for the handle.
        if unsafe { init() } != 0 || unsafe { first(0, &mut device) } != 0 {
            return None;
        }
        Some(Self {
            device,
            load: function!("nvmlDeviceGetUtilizationRates"),
            memory: function!("nvmlDeviceGetMemoryInfo"),
            temperature: function!("nvmlDeviceGetTemperature"),
            clock: function!("nvmlDeviceGetClockInfo"),
            power: function!("nvmlDeviceGetPowerUsage"),
            limit: function!("nvmlDeviceGetEnforcedPowerLimit"),
            fan: function!("nvmlDeviceGetFanSpeed"),
            slowed: function!("nvmlDeviceGetCurrentClocksThrottleReasons"),
            encoder: function!("nvmlDeviceGetEncoderUtilization"),
            decoder: function!("nvmlDeviceGetDecoderUtilization"),
        })
    }

    fn read(&self) -> Option<Gpu> {
        const GB: f32 = 1024.0 * 1024.0 * 1024.0;
        let device = self.device;
        let (mut load, mut memory, mut reasons) = ([0; 2], [0; 3], 0);
        let one = |get: &dyn Fn(*mut u32) -> i32| {
            let mut value = 0;
            if get(&mut value) == 0 { value as f32 } else { 0.0 }
        };
        // SAFETY: a live device handle and a place of the documented size for every answer.
        unsafe {
            if (self.load)(device, &mut load) != 0 || (self.memory)(device, &mut memory) != 0 {
                return None;
            }
            (self.slowed)(device, &mut reasons);
            Some(Gpu {
                load: load[0] as f32,
                total_gb: memory[0] as f32 / GB,
                used_gb: memory[2] as f32 / GB,
                temperature: one(&|to| (self.temperature)(device, 0, to)),
                clock: one(&|to| (self.clock)(device, 0, to)),
                memory_clock: one(&|to| (self.clock)(device, 2, to)),
                watts: one(&|to| (self.power)(device, to)) / 1000.0,
                watts_limit: one(&|to| (self.limit)(device, to)) / 1000.0,
                fan: one(&|to| (self.fan)(device, to)),
                slowed: reasons,
                encoder: one(&|to| (self.encoder)(device, to, &mut 0)),
                decoder: one(&|to| (self.decoder)(device, to, &mut 0)),
            })
        }
    }
}

// ---- once per recording --------------------------------------------------------

fn processor_name() -> String {
    use windows::{
        Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW},
        core::PCWSTR,
    };
    let (key, value) = (wide(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0"), wide("ProcessorNameString"));
    let mut text = [0u16; 128];
    let mut size = size_of_val(&text) as u32;
    // SAFETY: terminated names and a buffer of the size given.
    let result = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE, PCWSTR(key.as_ptr()), PCWSTR(value.as_ptr()), RRF_RT_REG_SZ, None,
            Some(text.as_mut_ptr().cast()), Some(&mut size),
        )
    };
    let name = String::from_utf16_lossy(&text[..text.iter().position(|unit| *unit == 0).unwrap_or(text.len())]);
    if result.is_ok() && !name.trim().is_empty() { name.trim().to_owned() } else { "unknown".into() }
}

fn power_plan() -> Option<String> {
    let mut scheme = std::ptr::null_mut();
    let mut name = [0u16; 128];
    let mut size = size_of_val(&name) as u32;
    // SAFETY: Windows allocates the scheme's id; the name goes into a buffer of the size given.
    unsafe {
        if PowerGetActiveScheme(std::ptr::null(), &mut scheme) != 0 || scheme.is_null() {
            return None;
        }
        let read = PowerReadFriendlyName(
            std::ptr::null(), scheme, std::ptr::null(), std::ptr::null(), name.as_mut_ptr().cast(), &mut size,
        );
        let _ = windows::Win32::Foundation::LocalFree(Some(windows::Win32::Foundation::HLOCAL(scheme.cast())));
        (read == 0).then(|| String::from_utf16_lossy(&name[..name.iter().position(|unit| *unit == 0).unwrap_or(0)]))
    }
}

/// Size and speed of each memory stick, from the firmware's own table.
fn memory_sticks() -> Vec<String> {
    use windows::Win32::System::SystemInformation::{GetSystemFirmwareTable, RSMB};
    // SAFETY: the first call asks for the size, the second fills a buffer of it.
    let table = unsafe {
        let mut table = vec![0u8; GetSystemFirmwareTable(RSMB, 0, None) as usize];
        let filled = GetSystemFirmwareTable(RSMB, 0, Some(&mut table)) as usize;
        table.truncate(filled);
        table
    };
    sticks(table.get(8..).unwrap_or_default())
}

fn sticks(mut table: &[u8]) -> Vec<String> {
    let mut found = Vec::new();
    while table.len() >= 4 && table[1] >= 4 {
        let (kind, length) = (table[0], table[1] as usize);
        let word = |at: usize| (at + 2 <= length).then(|| table.get(at..at + 2)).flatten().map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
        if kind == 17 && word(12) != 0 && word(12) != 0xffff {
            let size = if word(12) == 0x7fff {
                (u32::from(word(28)) | u32::from(word(30)) << 16) / 1024
            } else {
                u32::from(word(12)) / 1024
            };
            let speed = if word(32) != 0 { word(32) } else { word(21) };
            found.push(format!("{size} GB at {speed} MHz"));
        }
        // The strings of a record end with an empty one.
        let Some(rest) = table.get(length..) else { break };
        let Some(end) = rest.windows(2).position(|pair| pair == [0, 0]) else { break };
        table = &rest[end + 2..];
    }
    found
}

fn free_space(drive: &str) -> Option<f32> {
    use windows::{Win32::Storage::FileSystem::GetDiskFreeSpaceExW, core::PCWSTR};
    let mut free = 0;
    // SAFETY: a terminated root path and a place for the number.
    unsafe { GetDiskFreeSpaceExW(PCWSTR(wide(&format!("{drive}\\")).as_ptr()), Some(&mut free), None, None) }.ok()?;
    Some(free as f32 / (1u64 << 30) as f32)
}

fn local_stamp() -> (String, String) {
    use windows::Win32::System::SystemInformation::GetLocalTime;
    // SAFETY: only returns the local date and time.
    let t = unsafe { GetLocalTime() };
    (
        format!("pc-{:04}{:02}{:02}-{:02}{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond),
        format!("{:04}-{:02}-{:02} {:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute),
    )
}

// ---- the recorder ----------------------------------------------------------------

struct Sampler {
    counters: Option<Counters>,
    speed: Option<isize>,
    disk: [Option<isize>; 5],
    network: Option<isize>,
    /// On its own: hundreds of instances, so it is read every fifth time only.
    engines: Option<(Counters, Option<isize>)>,
    nvml: Option<Nvml>,
    buffer: Vec<u64>,
    small: Vec<u64>,
    before: HashMap<Pid, Process>,
    threads: Vec<[u64; 3]>,
    when: Instant,
    turn: u32,
    on_card: Vec<(String, f32)>,
}

impl Sampler {
    fn new() -> Self {
        let counters = Counters::open();
        let add = |path: &str| counters.as_ref().and_then(|c| c.add(path));
        let disk = |what: &str| add(&format!(r"\PhysicalDisk(*)\{what}"));
        let engines = Counters::open().map(|c| {
            let counter = c.add(r"\GPU Engine(*)\Utilization Percentage");
            (c, counter)
        });
        let mut new = Self {
            speed: add(r"\Processor Information(_Total)\% Processor Performance"),
            disk: [
                disk("% Idle Time"), disk("Disk Read Bytes/sec"), disk("Disk Write Bytes/sec"),
                disk("Avg. Disk sec/Read"), disk("Avg. Disk sec/Write"),
            ],
            network: add(r"\Network Interface(*)\Bytes Total/sec"),
            counters,
            engines,
            nvml: Nvml::load(),
            buffer: vec![0; 64 << 10],
            small: Vec::new(),
            before: HashMap::new(),
            threads: Vec::new(),
            when: Instant::now(),
            turn: 0,
            on_card: Vec::new(),
        };
        // The first reading only gives the starting point.
        new.take(0, 0.0);
        new
    }

    fn take(&mut self, game: Pid, at: f32) -> Sample {
        const GB: f32 = 1024.0 * 1024.0 * 1024.0;
        const MB: f64 = 1024.0 * 1024.0;
        let now = processes(&mut self.buffer);
        let threads = threads();
        let passed = self.when.elapsed().as_secs_f32().max(0.05);
        self.when = Instant::now();
        let mut sample = Sample { at, ..Sample::default() };

        // Shares of the whole processor, from the time each of its threads was not idle.
        let shares: Vec<[f32; 3]> = threads
            .iter()
            .zip(&self.threads)
            .map(|(new, old)| {
                let all = new[1].saturating_sub(old[1]).max(1) as f32;
                let idle = new[0].saturating_sub(old[0]) as f32;
                let interrupts = new[2].saturating_sub(old[2]) as f32;
                [(1.0 - idle / all).clamp(0.0, 1.0) * 100.0, (interrupts / all).min(1.0) * 100.0, all]
            })
            .collect();
        sample.cpu = mean(shares.iter().map(|s| s[0]));
        sample.busiest_thread = largest(shares.iter().map(|s| s[0]));
        sample.interrupts = mean(shares.iter().map(|s| s[1]));
        let (whole, measured) = whole_time(&shares, passed);
        let mut busy = 0.0;
        let mut programs: BTreeMap<String, f32> = BTreeMap::new();
        for (id, new) in &now {
            let Some(old) = self.before.get(id).filter(|old| old.created == new.created) else { continue };
            let share = new.time.saturating_sub(old.time) as f32 * 100.0 / whole;
            busy += share;
            if *id == game {
                sample.game = share;
                sample.hard_faults = new.hard_faults.saturating_sub(old.hard_faults) as f32 / passed;
                sample.game_read_mb = (new.read.saturating_sub(old.read) as f64 / MB) as f32 / passed;
                sample.game_write_mb = (new.written.saturating_sub(old.written) as f64 / MB) as f32 / passed;
            } else if share > 0.05 {
                *programs.entry(new.name.clone()).or_default() += share;
            }
        }
        if !measured {
            sample.cpu = busy.min(100.0);
        }
        if let Some(own) = now.get(&game) {
            sample.game_ram_gb = own.private as f32 / GB;
            sample.game_threads = own.threads;
        }
        sample.programs = programs.into_iter().collect();
        sample.programs.sort_by(|a, b| b.1.total_cmp(&a.1));
        sample.programs.truncate(8);
        self.threads = threads;

        self.memory(&mut sample);
        self.counted(&mut sample);
        sample.gpu = self.nvml.as_ref().and_then(Nvml::read);
        if self.turn % 5 == 0 {
            self.engines(game, &now);
        }
        sample.gpu_programs = self.on_card.clone();
        self.turn += 1;
        self.before = now;
        sample
    }

    fn memory(&self, sample: &mut Sample) {
        use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        const GB: f32 = 1024.0 * 1024.0 * 1024.0;
        let mut memory = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        // SAFETY: fills the sized structure.
        if unsafe { GlobalMemoryStatusEx(&mut memory) }.is_ok() {
            sample.ram_total_gb = memory.ullTotalPhys as f32 / GB;
            sample.ram_free_gb = memory.ullAvailPhys as f32 / GB;
            sample.commit_limit_gb = memory.ullTotalPageFile as f32 / GB;
            sample.commit_gb = memory.ullTotalPageFile.saturating_sub(memory.ullAvailPageFile) as f32 / GB;
        }
    }

    fn counted(&mut self, sample: &mut Sample) {
        const MB: f64 = 1024.0 * 1024.0;
        let Some(counters) = &self.counters else { return };
        counters.collect();
        sample.speed = counters.values(self.speed, &mut self.small).first().map(|(_, value)| *value as f32).filter(|v| *v > 0.0);
        let mut disks: BTreeMap<String, Disk> = BTreeMap::new();
        for (which, counter) in self.disk.iter().enumerate() {
            for (name, value) in counters.values(*counter, &mut self.small) {
                // "0 C: D:" is disk 0 with its drives.
                let Some((_, drives)) = name.split_once(' ') else { continue };
                let disk = disks.entry(drives.to_owned()).or_insert_with(|| Disk { name: drives.to_owned(), ..Disk::default() });
                match which {
                    0 => disk.busy = (100.0 - value).clamp(0.0, 100.0) as f32,
                    1 => disk.read_mb = (value / MB) as f32,
                    2 => disk.write_mb = (value / MB) as f32,
                    3 => disk.read_ms = (value * 1000.0) as f32,
                    _ => disk.write_ms = (value * 1000.0) as f32,
                }
            }
        }
        sample.disks = disks.into_values().collect();
        sample.network_mb = counters.values(self.network, &mut self.small).iter().map(|(_, value)| (value / MB) as f32).sum();
    }

    /// The busiest engine of each other program, like the Task Manager's column.
    fn engines(&mut self, game: Pid, now: &HashMap<Pid, Process>) {
        let Some((counters, counter)) = &self.engines else { return };
        counters.collect();
        let mut engines: HashMap<(Pid, String), f64> = HashMap::new();
        for (name, value) in counters.values(*counter, &mut self.small) {
            // pid_1234_luid_0x0_0x1_phys_0_eng_0_engtype_3D
            let Some((id, rest)) = name.strip_prefix("pid_").and_then(|n| n.split_once('_')) else { continue };
            let Ok(id) = id.parse::<Pid>() else { continue };
            if id != game {
                *engines.entry((id, rest.to_owned())).or_default() += value;
            }
        }
        let mut programs: BTreeMap<String, f32> = BTreeMap::new();
        for ((id, _), value) in engines {
            let Some(process) = now.get(&id) else { continue };
            let top = programs.entry(process.name.clone()).or_default();
            *top = top.max(value as f32);
        }
        self.on_card = programs.into_iter().filter(|(_, share)| *share >= 1.0).collect();
        self.on_card.sort_by(|a, b| b.1.total_cmp(&a.1));
        self.on_card.truncate(5);
    }
}

/// The log the running game writes to, and from where on it is this run's.
fn game_log(base: &Path, since: SystemTime) -> Tail {
    let newest = |dir: &Path| -> Option<PathBuf> {
        fs::read_dir(dir)
            .ok()?
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .filter_map(|entry| Some((entry.metadata().ok()?.created().ok()?, entry.path())))
            .max()
            .filter(|(created, _)| *created + Duration::from_secs(90) >= since)
            .map(|(_, path)| path)
    };
    // A benchmark's game writes to its run's folder, a game started with Play to the launcher's log.
    if let Some(log) = newest(&base.join("benchmarks"))
        .and_then(|run| newest(&run))
        .map(|run| run.join("victory.log"))
        .filter(|log| log.is_file())
    {
        return Tail::new(log, 0);
    }
    let log = base.join("logs").join("launcher.log");
    let from = fs::metadata(&log).map_or(0, |meta| meta.len());
    Tail::new(log, from)
}

fn begin(base: &Path, id: Pid, game: &Process) -> std::io::Result<Recording> {
    let hardware = crate::hardware::detect();
    let (name, started) = local_stamp();
    let logs = folder(base);
    fs::create_dir_all(&logs)?;
    let mut csv = fs::File::create(logs.join(format!("{name}.csv")))?;
    writeln!(csv, "{HEADER}")?;
    let (processor, card) = (processor_name(), hardware.gpu.clone().unwrap_or_else(|| "unknown".into()));
    let sticks = memory_sticks();
    let head = vec![
        format!("Whiskey {} PC log, started {started}", crate::updater::CURRENT_VERSION),
        format!("Game: {}.exe, process {id}", game.name),
        format!("Processor: {processor}, {} threads", hardware.logical_cores),
        format!("Graphics card: {card}, driver {}", hardware.driver.clone().unwrap_or_else(|| "unknown".into())),
        format!("Memory: {}", if sticks.is_empty() { "unknown".into() } else { sticks.join(" + ") }),
        hardware.os.replacen(" · ", " ", 1),
        format!("Power plan: {}", power_plan().unwrap_or_else(|| "unknown".into())),
        "Not measured: the processor's temperature. Windows only gives it to special drivers.".into(),
    ];
    Ok(Recording {
        text: logs.join(format!("{name}.txt")),
        name,
        csv,
        head,
        processor,
        card,
        samples: Vec::new(),
        frames: Frames::default(),
    })
}

fn drives(base: &Path) -> Vec<(String, f32)> {
    let mut letters: Vec<String> = Vec::new();
    let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    let config = crate::config::Config::read_saved(base).ok().flatten();
    let paths = config.iter().flat_map(|c| [&c.paths.game_dir, &c.paths.cache_dir, &c.paths.data_dir]);
    for letter in std::iter::once(system).chain(paths.filter_map(|path| path.to_str()?.get(..2).map(str::to_owned))) {
        let letter = letter.to_ascii_uppercase();
        if letter.ends_with(':') && !letters.contains(&letter) {
            letters.push(letter);
        }
    }
    letters.into_iter().filter_map(|letter| free_space(&letter).map(|free| (letter, free))).collect()
}

/// The game: the largest `vodka.exe`. Its short-lived helpers never get big.
fn find(all: &HashMap<Pid, Process>) -> Option<(Pid, Process)> {
    all.iter()
        .filter(|(_, p)| p.name.eq_ignore_ascii_case("vodka") && p.private > 1 << 30)
        .max_by_key(|(_, p)| p.private)
        .map(|(id, p)| (*id, p.clone()))
}

pub(super) fn watch(base: &Path) {
    let mut buffer = vec![0; 64 << 10];
    loop {
        std::thread::sleep(Duration::from_secs(3));
        let Some((id, game)) = find(&processes(&mut buffer)) else { continue };
        let result = record(base, id, &game);
        show(|view| {
            view.recording = false;
            view.live = None;
            view.problem = result.err().map(|error| error.to_string());
        });
        // A log that cannot be written must not be tried again every three seconds.
        while processes(&mut buffer).get(&id).is_some_and(|p| p.created == game.created) {
            std::thread::sleep(Duration::from_secs(3));
        }
    }
}

fn record(base: &Path, id: Pid, game: &Process) -> std::io::Result<()> {
    // 100 ns since 1601.
    let started = UNIX_EPOCH + Duration::from_millis((game.created / 10_000 - 11_644_473_600_000).max(0) as u64);
    let mut recording = begin(base, id, game)?;
    let mut log = game_log(base, started);
    let mut sampler = Sampler::new();
    let begun = Instant::now();
    let mut next = Duration::from_secs(EVERY);
    loop {
        std::thread::sleep(next.saturating_sub(begun.elapsed()));
        // After the PC slept, or was too full to keep up, go on from now.
        next = next.max(begun.elapsed()) + Duration::from_secs(EVERY);
        let at = begun.elapsed().as_secs_f32();
        let sample = sampler.take(id, at);
        let alive = sampler.before.get(&id).is_some_and(|p| p.created == game.created);
        log.read(|line| recording.frames.line(line, at));
        if !alive {
            break;
        }
        recording.add(sample)?;
        if recording.samples.len() % 15 == 0 {
            recording.sum_up(&drives(base))?;
        }
    }
    recording.sum_up(&drives(base))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_sticks_are_read_from_the_firmware_table() {
        let mut stick = vec![0u8; 34];
        (stick[0], stick[1]) = (17, 34);
        stick[12..14].copy_from_slice(&8192u16.to_le_bytes());
        stick[21..23].copy_from_slice(&3200u16.to_le_bytes());
        stick[32..34].copy_from_slice(&3000u16.to_le_bytes());
        stick.extend(b"DIMM\0\0");
        let mut empty = stick.clone();
        empty[12..14].fill(0);
        let table = [[1, 4, 0, 0, 0, 0].to_vec(), stick, empty].concat();
        assert_eq!(sticks(&table), ["8 GB at 3000 MHz"]);
        assert!(sticks(&[]).is_empty() && sticks(&[17, 200, 0, 0]).is_empty());
    }

    #[test]
    fn this_pc_can_be_measured() {
        let id = std::process::id();
        let mut sampler = Sampler::new();
        std::thread::sleep(Duration::from_millis(300));
        let sample = sampler.take(id, 2.0);
        assert!(sample.cpu > 0.0 && sample.cpu <= 100.0 && sample.ram_total_gb > 1.0);
        assert!(sampler.before.contains_key(&id) && sample.game_threads > 0);
        assert_eq!(row(&sample).split(',').count(), HEADER.split(',').count());
    }
}

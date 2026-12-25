//! Ours (`LARP_SAMPLE=<file>`, for one test run): which code the processor's
//! time goes to. A thread of its own looks a hundred times a second at every
//! thread of this process that worked since the last look, and notes where
//! it is, how many processor ticks it used since, and which places of this
//! program it was called from. `<file>` gets the notes, `<file>.txt` the
//! modules and thread names that go with them. Nothing is read but
//! addresses, and without the variable nothing runs.
//!
//! While a thread is held it may own any lock, the allocator's too: between
//! `SuspendThread` and `ResumeThread` only system calls are made.

use std::collections::HashMap;
use std::io::Write;
use std::time::Duration;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HMODULE, INVALID_HANDLE_VALUE, LocalFree};
use windows_sys::Win32::System::Diagnostics::Debug::{
    CONTEXT, CONTEXT_CONTROL_AMD64, GetThreadContext, ReadProcessMemory,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::ProcessStatus::{
    EnumProcessModules, GetModuleFileNameExW, GetModuleInformation, MODULEINFO,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetCurrentThread, GetCurrentThreadId, GetThreadDescription, OpenThread,
    ResumeThread, SetThreadPriority, SuspendThread, THREAD_GET_CONTEXT, THREAD_PRIORITY_HIGHEST,
    THREAD_QUERY_INFORMATION, THREAD_SUSPEND_RESUME,
};

const TICK: Duration = Duration::from_millis(9);
/// Fewer ticks than this since the last look: the thread did next to nothing.
const WORKED: u64 = 40_000;
const STACK: usize = 192;
/// Bytes of one note: thread, ticks, where, and four callers.
const NOTE: usize = 32;
const CALLERS: usize = 4;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn QueryThreadCycleTime(thread: HANDLE, cycles: *mut u64) -> i32;
}

#[repr(C, align(16))]
struct Registers(CONTEXT);

struct Seen {
    handle: HANDLE,
    cycles: u64,
    round: u32,
}

/// Starts it once, if asked for.
pub(crate) fn start() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let Some(path) = std::env::var_os("LARP_SAMPLE").filter(|p| !p.is_empty()) else { return };
        let _ = std::thread::Builder::new().name("larp-cpusample".into()).spawn(move || {
            if let Err(why) = run(std::path::Path::new(&path)) {
                tracing::warn!("cpu sample: stopped: {why}");
            }
        });
        tracing::info!("cpu sample: noting where the processor's time goes (LARP_SAMPLE)");
    });
}

fn run(path: &std::path::Path) -> std::io::Result<()> {
    let mut notes = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(path)?);
    let beside = path.with_extension("txt");
    // SAFETY: the pseudo handle of this thread.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
    let (exe, exe_len) = module(unsafe { GetModuleHandleW(std::ptr::null()) }).unwrap_or((0, 0));
    let mut threads: HashMap<u32, Seen> = HashMap::new();
    let mut names: HashMap<u32, String> = HashMap::new();
    let mut order: Vec<u32> = Vec::new();
    let mut registers = Box::new(Registers(unsafe { std::mem::zeroed() }));
    let mut stack = Box::new([0u64; STACK]);
    let mut round = 0u32;
    loop {
        // Once a second: the threads there are now. (No thread is held here.)
        if round % 110 == 0 {
            refresh(&mut threads, &mut names, round);
            order = threads.keys().copied().collect();
        }
        if round % 1_100 == 0 {
            describe(&beside, exe, exe_len, &names)?;
            notes.flush()?;
        }
        round = round.wrapping_add(1);
        for id in &order {
            let Some(seen) = threads.get_mut(id) else { continue };
            let mut cycles = 0;
            // SAFETY: a handle we keep open, and a place for one number.
            if unsafe { QueryThreadCycleTime(seen.handle, &mut cycles) } == 0 {
                continue;
            }
            let worked = cycles.saturating_sub(seen.cycles);
            if worked < WORKED {
                continue;
            }
            seen.cycles = cycles;
            let Some((at, read)) = look(seen.handle, &mut registers, &mut stack) else { continue };
            let mut callers = [0u32; CALLERS];
            let mut n = 0;
            for &word in &stack[..read] {
                let word = word as usize;
                if word > exe + 16 && word < exe + exe_len && called(word) {
                    callers[n] = (word - exe) as u32;
                    n += 1;
                    if n == CALLERS {
                        break;
                    }
                }
            }
            notes.write_all(&note(*id, worked, at, callers))?;
        }
        std::thread::sleep(TICK);
    }
}

/// Where a thread is, and how many words of its stack were read. The thread
/// is held for a few microseconds.
fn look(thread: HANDLE, registers: &mut Registers, stack: &mut [u64; STACK]) -> Option<(u64, usize)> {
    registers.0.ContextFlags = CONTEXT_CONTROL_AMD64;
    // SAFETY: a handle with the rights for these calls; the registers are
    // aligned as the call wants, and the stack is read by the system, which
    // fails instead of faulting where there is none. Resumed on every path.
    unsafe {
        if SuspendThread(thread) == u32::MAX {
            return None;
        }
        let known = GetThreadContext(thread, &mut registers.0) != 0;
        let mut read = 0usize;
        if known {
            let from = registers.0.Rsp as usize;
            // Up to the end of the page if the page after it is not there.
            for bytes in [STACK * 8, (4096 - (from & 4095)).min(STACK * 8) & !7] {
                if ReadProcessMemory(GetCurrentProcess(), from as *const _, stack.as_mut_ptr().cast(), bytes, &mut read)
                    != 0
                {
                    break;
                }
                read = 0;
            }
        }
        ResumeThread(thread);
        known.then_some((registers.0.Rip, read / 8))
    }
}

/// Whether the bytes before `at`, inside this program's own code, are a call.
fn called(at: usize) -> bool {
    // SAFETY: `at - 7..at` is inside this program's image, which stays mapped.
    is_call(unsafe { &*((at - 7) as *const [u8; 7]) })
}

fn is_call(b: &[u8; 7]) -> bool {
    // call rel32; call [rip+x] or [reg+x32]; call [reg+x8]; call reg / [reg].
    b[2] == 0xE8
        || b[1] == 0xFF && matches!(b[2], 0x15 | 0x90..=0x97)
        || b[4] == 0xFF && matches!(b[5], 0x50..=0x57)
        || b[5] == 0xFF && matches!(b[6], 0xD0..=0xD7 | 0x10..=0x17)
}

fn note(thread: u32, worked: u64, at: u64, callers: [u32; CALLERS]) -> [u8; NOTE] {
    let mut out = [0; NOTE];
    out[..4].copy_from_slice(&thread.to_le_bytes());
    out[4..8].copy_from_slice(&u32::try_from(worked).unwrap_or(u32::MAX).to_le_bytes());
    out[8..16].copy_from_slice(&at.to_le_bytes());
    for (place, caller) in out[16..].chunks_exact_mut(4).zip(callers) {
        place.copy_from_slice(&caller.to_le_bytes());
    }
    out
}

fn module(handle: HMODULE) -> Option<(usize, usize)> {
    // SAFETY: a module handle of this process, and a place for the answer.
    let mut info: MODULEINFO = unsafe { std::mem::zeroed() };
    let ok = unsafe { GetModuleInformation(GetCurrentProcess(), handle, &mut info, size_of::<MODULEINFO>() as u32) };
    (ok != 0).then_some((info.lpBaseOfDll as usize, info.SizeOfImage as usize))
}

fn refresh(threads: &mut HashMap<u32, Seen>, names: &mut HashMap<u32, String>, round: u32) {
    // SAFETY: a snapshot of our own, closed below, and an entry whose size is
    // set; the handles opened here are closed when their thread is gone.
    unsafe {
        let shot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if shot == INVALID_HANDLE_VALUE {
            return;
        }
        let (me, us) = (GetCurrentThreadId(), GetCurrentProcessId());
        let mut entry: THREADENTRY32 = std::mem::zeroed();
        entry.dwSize = size_of::<THREADENTRY32>() as u32;
        let mut more = Thread32First(shot, &mut entry);
        while more != 0 {
            let id = entry.th32ThreadID;
            if entry.th32OwnerProcessID == us && id != me {
                let seen = threads.entry(id).or_insert_with(|| {
                    let rights = THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION;
                    let handle = OpenThread(rights, 0, id);
                    let mut cycles = 0;
                    QueryThreadCycleTime(handle, &mut cycles);
                    Seen { handle, cycles, round }
                });
                seen.round = round;
                if !seen.handle.is_null() && names.get(&id).is_none_or(|n| n.is_empty()) {
                    names.insert(id, name(seen.handle));
                }
            }
            more = Thread32Next(shot, &mut entry);
        }
        CloseHandle(shot);
        threads.retain(|_, seen| {
            let here = seen.round == round && !seen.handle.is_null();
            if !here && !seen.handle.is_null() {
                CloseHandle(seen.handle);
            }
            here
        });
    }
}

fn name(thread: HANDLE) -> String {
    let mut text = std::ptr::null_mut();
    // SAFETY: the system allocates the text; it is freed after it is copied.
    unsafe {
        if GetThreadDescription(thread, &mut text) < 0 || text.is_null() {
            return String::new();
        }
        let len = (0..256).take_while(|&i| *text.add(i) != 0).count();
        let name = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
        LocalFree(text.cast());
        name.replace(['\r', '\n', '\t'], " ")
    }
}

fn describe(path: &std::path::Path, exe: usize, exe_len: usize, names: &HashMap<u32, String>) -> std::io::Result<()> {
    let mut out = format!("exe\t{exe:x}\t{exe_len:x}\n");
    let mut handles: Vec<HMODULE> = vec![std::ptr::null_mut(); 1024];
    let mut bytes = 0;
    // SAFETY: a list of the size given; each handle is this process's own.
    unsafe {
        let room = (handles.len() * size_of::<HMODULE>()) as u32;
        if EnumProcessModules(GetCurrentProcess(), handles.as_mut_ptr(), room, &mut bytes) == 0 {
            bytes = 0;
        }
        for &handle in handles.iter().take(bytes.min(room) as usize / size_of::<HMODULE>()) {
            let mut text = [0u16; 512];
            let len = GetModuleFileNameExW(GetCurrentProcess(), handle, text.as_mut_ptr(), text.len() as u32) as usize;
            let full = String::from_utf16_lossy(&text[..len.min(text.len())]);
            // Only the file's name: the folders say who the user is.
            let file = full.rsplit(['\\', '/']).next().unwrap_or("");
            if let Some((at, size)) = module(handle) {
                out += &format!("module\t{at:x}\t{size:x}\t{file}\n");
            }
        }
    }
    for (id, name) in names {
        out += &format!("thread\t{id}\t{name}\n");
    }
    std::fs::write(path, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_are_told_from_other_code() {
        assert!(is_call(&[0x90, 0x90, 0xE8, 1, 2, 3, 4]), "call rel32");
        assert!(is_call(&[0x90, 0xFF, 0x15, 1, 2, 3, 4]), "call [rip+x]");
        assert!(is_call(&[0x90, 0xFF, 0x90, 1, 2, 3, 4]), "call [rax+x]");
        assert!(is_call(&[0x90, 0x90, 0x90, 0x48, 0xFF, 0x50, 0x18]), "call [rax+0x18]");
        assert!(is_call(&[0x90, 0x90, 0x90, 0x90, 0x90, 0xFF, 0xD0]), "call rax");
        assert!(!is_call(&[0x90; 7]));
        assert!(!is_call(&[0x48, 0x89, 0x5C, 0x24, 0x08, 0x57, 0x90]));
    }

    #[test]
    fn a_note_is_laid_out_as_the_reader_expects() {
        let n = note(7, u64::MAX, 0x1_0000_0002, [1, 2, 3, 4]);
        assert_eq!(n[..8], [7, 0, 0, 0, 255, 255, 255, 255]);
        assert_eq!(n[8..16], [2, 0, 0, 0, 1, 0, 0, 0]);
        assert_eq!(n[16..], [1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 4, 0, 0, 0]);
    }

    #[test]
    fn a_thread_is_looked_at_and_goes_on() {
        use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
        static STOP: AtomicBool = AtomicBool::new(false);
        static COUNT: AtomicU64 = AtomicU64::new(0);
        let busy = std::thread::spawn(|| {
            while !STOP.load(Relaxed) {
                COUNT.fetch_add(1, Relaxed);
            }
        });
        std::thread::sleep(Duration::from_millis(20));
        let mut threads = HashMap::new();
        let mut names = HashMap::new();
        refresh(&mut threads, &mut names, 1);
        assert!(!threads.is_empty());
        let mut registers = Box::new(Registers(unsafe { std::mem::zeroed() }));
        let mut stack = Box::new([0u64; STACK]);
        for _ in 0..200 {
            for seen in threads.values() {
                if let Some((at, read)) = look(seen.handle, &mut registers, &mut stack) {
                    assert!(at != 0 && read <= STACK);
                }
            }
        }
        let before = COUNT.load(Relaxed);
        std::thread::sleep(Duration::from_millis(20));
        assert!(COUNT.load(Relaxed) > before, "the thread goes on");
        STOP.store(true, Relaxed);
        busy.join().unwrap();
        refresh(&mut threads, &mut names, 2);
    }
}

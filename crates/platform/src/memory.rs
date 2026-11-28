//! How short of memory the kernel says the system is, and what one process costs.

#[cfg(target_os = "macos")]
use std::ffi::{c_char, c_int, c_void};

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn sysctlbyname(name: *const c_char, old: *mut c_void, old_len: *mut usize, new: *const c_void, new_len: usize) -> c_int;
    fn proc_pid_rusage(pid: c_int, flavor: c_int, buffer: *mut c_void) -> c_int;
    fn mach_timebase_info(info: *mut [u32; 2]) -> c_int;
    fn malloc_zone_pressure_relief(zone: *mut c_void, goal: usize) -> usize;
    fn proc_pidinfo(pid: c_int, flavor: c_int, arg: u64, buffer: *mut c_void, size: c_int) -> c_int;
    fn proc_pidpath(pid: c_int, buffer: *mut c_void, size: u32) -> c_int;
    #[link_name = "kill"]
    fn kill_process(pid: c_int, signal: c_int) -> c_int;
    static _dispatch_source_type_memorypressure: c_void;
    fn dispatch_get_global_queue(identifier: isize, flags: usize) -> *mut c_void;
    fn dispatch_source_create(kind: *const c_void, handle: usize, mask: usize, queue: *mut c_void) -> *mut c_void;
    fn dispatch_source_set_event_handler(source: *mut c_void, handler: *const block2::Block<dyn Fn()>);
    fn dispatch_resume(object: *mut c_void);
}

#[cfg(target_os = "macos")]
const MEMORYPRESSURE_WARN_OR_CRITICAL: usize = 0x2 | 0x4;

#[cfg(target_os = "macos")]
const RUSAGE_INFO_V2: c_int = 2;

/// `struct rusage_info_v2` from `<sys/resource.h>`.
#[cfg(target_os = "macos")]
#[repr(C)]
#[derive(Default)]
struct RusageInfoV2 {
    _uuid: [u8; 16],
    user_time: u64,
    system_time: u64,
    _wakeups_pageins_wired_resident: [u64; 5],
    phys_footprint: u64,
    _rest: [u64; 10],
}

#[cfg(target_os = "macos")]
const PROC_PIDTBSDINFO: c_int = 3;
#[cfg(target_os = "macos")]
const PROC_PIDPATHINFO_MAXSIZE: usize = 4096;
#[cfg(target_os = "macos")]
const SIGKILL: c_int = 9;

/// `struct proc_bsdinfo` from `<sys/proc_info.h>`.
#[cfg(target_os = "macos")]
#[repr(C)]
#[derive(Default)]
struct ProcBsdInfo {
    _ids: [u32; 12],
    _names: [u32; 12],
    _counts: [u32; 6],
    start_sec: u64,
    start_usec: u64,
}

/// What a process costs: the memory Activity Monitor shows and the CPU time it has used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Usage {
    pub footprint: u64,
    pub cpu_ns: u64,
}

/// The usage of a process of this user, `None` when it is gone or not readable.
#[cfg(target_os = "macos")]
pub fn usage(pid: i32) -> Option<Usage> {
    let mut info = RusageInfoV2::default();
    // SAFETY: `info` has the layout of `rusage_info_v2`, the flavor written for `RUSAGE_INFO_V2`.
    if unsafe { proc_pid_rusage(pid, RUSAGE_INFO_V2, (&raw mut info).cast()) } != 0 {
        return None;
    }
    let mut base = [0u32; 2];
    // SAFETY: `base` has the layout of `mach_timebase_info_data_t` (numer, denom).
    unsafe { mach_timebase_info(&raw mut base) };
    let [numer, denom] = base.map(u128::from);
    // The CPU times are in Mach absolute time units, which are not nanoseconds on Apple silicon.
    let cpu_ns = (u128::from(info.user_time + info.system_time) * numer / denom.max(1)) as u64;
    Some(Usage { footprint: info.phys_footprint, cpu_ns })
}

/// The usage of a process of this user, `None` when it is gone or not readable: its resident
/// private memory (what only it holds, shared DLL pages left out) and its CPU time.
#[cfg(windows)]
pub fn usage(pid: i32) -> Option<Usage> {
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME};
    use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
    use windows_sys::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    let pid = u32::try_from(pid).ok()?;
    // SAFETY: a handle opened here is closed below; null means no access.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return None;
    }
    // SAFETY: all-zero counters and times are valid out-parameters of the sizes passed.
    let (mut counters, mut times): (PROCESS_MEMORY_COUNTERS_EX, [FILETIME; 4]) = unsafe { std::mem::zeroed() };
    counters.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    // SAFETY: `process` is open with query access; the pointers are valid for the calls, and the
    // EX struct starts with the plain counters, which is how `GetProcessMemoryInfo` takes it.
    let read = unsafe {
        GetProcessMemoryInfo(process, (&raw mut counters).cast(), counters.cb) != 0
            && GetProcessTimes(process, &raw mut times[0], &raw mut times[1], &raw mut times[2], &raw mut times[3]) != 0
    };
    // SAFETY: closes the handle opened above.
    unsafe { CloseHandle(process) };
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    read.then(|| Usage { footprint: counters.PrivateUsage as u64, cpu_ns: (ticks(times[2]) + ticks(times[3])) * 100 })
}

/// When the process started, in microseconds since the epoch on macOS; two readings differ when a
/// process id was reused. `None` when it is gone or not readable.
#[cfg(target_os = "macos")]
pub fn started(pid: i32) -> Option<u64> {
    let mut info = ProcBsdInfo::default();
    let size = size_of::<ProcBsdInfo>() as c_int;
    // SAFETY: `info` has the layout of `proc_bsdinfo`, the flavor written for `PROC_PIDTBSDINFO`.
    let read = unsafe { proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
    (read == size).then(|| info.start_sec * 1_000_000 + info.start_usec)
}

/// The executable of the process, `None` when it is gone or not readable.
#[cfg(target_os = "macos")]
pub fn executable(pid: i32) -> Option<std::path::PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    let mut buffer = vec![0u8; PROC_PIDPATHINFO_MAXSIZE];
    // SAFETY: `buffer` is writable for the length passed.
    let len = unsafe { proc_pidpath(pid, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
    (len > 0).then(|| std::path::PathBuf::from(std::ffi::OsStr::from_bytes(&buffer[..len as usize])))
}

/// Ends the process at once.
#[cfg(target_os = "macos")]
pub fn kill(pid: i32) {
    // SAFETY: sends SIGKILL to a process id; the caller has checked what the id names.
    unsafe { kill_process(pid, SIGKILL) };
}

/// When the process was created, in 100 ns ticks since 1601; two readings differ when a process id
/// was reused. `None` when it is gone or not readable.
#[cfg(windows)]
pub fn started(pid: i32) -> Option<u64> {
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME};
    use windows_sys::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    let pid = u32::try_from(pid).ok()?;
    // SAFETY: a handle opened here is closed below; null means no access.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return None;
    }
    // SAFETY: all-zero times are valid out-parameters.
    let mut times: [FILETIME; 4] = unsafe { std::mem::zeroed() };
    // SAFETY: `process` is open with query access; the pointers are valid for the call.
    let read = unsafe { GetProcessTimes(process, &raw mut times[0], &raw mut times[1], &raw mut times[2], &raw mut times[3]) != 0 };
    // SAFETY: closes the handle opened above.
    unsafe { CloseHandle(process) };
    read.then(|| (u64::from(times[0].dwHighDateTime) << 32) | u64::from(times[0].dwLowDateTime))
}

/// The executable of the process, `None` when it is gone or not readable.
#[cfg(windows)]
pub fn executable(pid: i32) -> Option<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    let pid = u32::try_from(pid).ok()?;
    // SAFETY: a handle opened here is closed below; null means no access.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return None;
    }
    let mut buffer = [0u16; 1024];
    let mut len = buffer.len() as u32;
    // SAFETY: `process` is open with query access; `buffer` is writable for `len` units, which the call updates.
    let read = unsafe { QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &mut len) != 0 };
    // SAFETY: closes the handle opened above.
    unsafe { CloseHandle(process) };
    read.then(|| std::path::PathBuf::from(std::ffi::OsString::from_wide(&buffer[..len as usize])))
}

/// Ends the process at once.
#[cfg(windows)]
pub fn kill(pid: i32) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
    let Ok(pid) = u32::try_from(pid) else { return };
    // SAFETY: a handle opened here is closed below; null means no access.
    let process = unsafe { OpenProcess(PROCESS_TERMINATE, 0, pid) };
    if !process.is_null() {
        // SAFETY: `process` is open with terminate access; the caller has checked what the id names.
        unsafe {
            TerminateProcess(process, 1);
            CloseHandle(process);
        }
    }
}

/// How short of memory the system is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Normal,
    Warning,
    Critical,
}

/// The memory pressure level the kernel reports.
#[cfg(target_os = "macos")]
pub fn pressure() -> Level {
    let (mut level, mut len): (c_int, usize) = (0, size_of::<c_int>());
    // SAFETY: the name is NUL-terminated and `level` is a `c_int` of the length passed.
    let read = unsafe { sysctlbyname(c"kern.memorystatus_vm_pressure_level".as_ptr(), (&raw mut level).cast(), &raw mut len, std::ptr::null(), 0) };
    match (read, level) {
        (0, 4..) => Level::Critical,
        (0, 2..) => Level::Warning,
        _ => Level::Normal,
    }
}

/// Calls `wake` from a background thread each time the kernel raises its memory pressure to warning
/// or critical, for the rest of the process.
#[cfg(target_os = "macos")]
pub fn on_pressure(wake: impl Fn() + Send + 'static) {
    let handler = block2::RcBlock::new(wake);
    // SAFETY: the memory pressure source type is a static of libdispatch, the global queue is never
    // freed, and the source copies the handler block; the source is kept for the process lifetime.
    unsafe {
        let queue = dispatch_get_global_queue(0, 0);
        let source = dispatch_source_create(&raw const _dispatch_source_type_memorypressure, 0, MEMORYPRESSURE_WARN_OR_CRITICAL, queue);
        if !source.is_null() {
            dispatch_source_set_event_handler(source, &*handler);
            dispatch_resume(source);
        }
    }
}

/// Whether the system is in Low Power Mode.
#[cfg(target_os = "macos")]
pub fn saving_power() -> bool {
    objc2_foundation::NSProcessInfo::processInfo().isLowPowerModeEnabled()
}

/// Hands memory freed inside the process back to the system, after a burst such as compiling the
/// filter lists or closing a window.
#[cfg(target_os = "macos")]
pub fn release_free() {
    // SAFETY: a null zone means every malloc zone, and a goal of 0 asks for all free pages.
    unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
}

/// The Windows heap decommits free pages itself.
#[cfg(windows)]
pub fn release_free() {}

/// Windows signals low memory as critical; nine tenths of physical memory in use counts as a warning.
#[cfg(windows)]
pub fn pressure() -> Level {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Memory::{CreateMemoryResourceNotification, LowMemoryResourceNotification, QueryMemoryResourceNotification};
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut low = 0;
    // SAFETY: a handle created here is closed below; null means the system gave none.
    let notification = unsafe { CreateMemoryResourceNotification(LowMemoryResourceNotification) };
    if !notification.is_null() {
        // SAFETY: `notification` is a valid notification handle and `low` a valid out-parameter.
        unsafe {
            QueryMemoryResourceNotification(notification, &mut low);
            CloseHandle(notification);
        }
    }
    if low != 0 {
        return Level::Critical;
    }
    // SAFETY: an all-zero MEMORYSTATUSEX is valid; the call needs only its length set.
    let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    status.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    // SAFETY: `status` is a valid, sized out-parameter.
    let read = unsafe { GlobalMemoryStatusEx(&mut status) };
    if read != 0 && status.dwMemoryLoad >= 90 { Level::Warning } else { Level::Normal }
}

/// Calls `wake` from a background thread while the system is low on memory, at most every ten
/// seconds, for the rest of the process.
#[cfg(windows)]
pub fn on_pressure(wake: impl Fn() + Send + 'static) {
    use windows_sys::Win32::System::Memory::{CreateMemoryResourceNotification, LowMemoryResourceNotification};
    use windows_sys::Win32::System::Threading::{INFINITE, WaitForSingleObject};
    // SAFETY: the handle is kept open for the process lifetime; null means the system gave none.
    let notification = unsafe { CreateMemoryResourceNotification(LowMemoryResourceNotification) } as usize;
    if notification == 0 {
        return;
    }
    std::thread::spawn(move || {
        // SAFETY: the handle stays open, and a notification handle is waitable.
        while unsafe { WaitForSingleObject(notification as _, INFINITE) } == 0 {
            wake();
            std::thread::sleep(std::time::Duration::from_secs(10));
        }
    });
}

/// Whether Battery Saver is on.
#[cfg(windows)]
pub fn saving_power() -> bool {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    // SAFETY: an all-zero SYSTEM_POWER_STATUS is a valid out-parameter.
    let mut status: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    // SAFETY: `status` is a valid, sized out-parameter.
    unsafe { GetSystemPowerStatus(&mut status) != 0 && status.SystemStatusFlag == 1 }
}

#[cfg(test)]
mod tests {
    #[cfg(target_os = "macos")]
    #[test]
    fn the_level_is_readable() {
        let (mut level, mut len): (std::ffi::c_int, usize) = (0, size_of::<std::ffi::c_int>());
        // SAFETY: as in `pressure`.
        let read = unsafe { super::sysctlbyname(c"kern.memorystatus_vm_pressure_level".as_ptr(), (&raw mut level).cast(), &raw mut len, std::ptr::null(), 0) };
        assert_eq!(read, 0);
        assert!([1, 2, 4].contains(&level));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_level_is_one_of_three() {
        let read = super::pressure();
        assert!([super::Level::Normal, super::Level::Warning, super::Level::Critical].contains(&read));
        super::saving_power();
    }

    #[test]
    fn this_process_is_identified() {
        let pid = std::process::id() as i32;
        assert!(super::started(pid).is_some_and(|t| t > 0));
        assert_eq!(super::executable(pid).unwrap().canonicalize().unwrap(), std::env::current_exe().unwrap().canonicalize().unwrap());
    }

    #[test]
    fn a_pressure_listener_can_be_installed() {
        super::on_pressure(|| {});
    }

    #[cfg(windows)]
    #[test]
    fn the_load_is_readable() {
        super::pressure();
        super::saving_power();
    }

    #[test]
    fn this_process_has_a_footprint_and_uses_cpu() {
        let before = super::usage(std::process::id() as i32).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < std::time::Duration::from_millis(50) {
            std::hint::black_box(start.elapsed());
        }
        let after = super::usage(std::process::id() as i32).unwrap();
        assert!(before.footprint > 1 << 20);
        assert!(after.cpu_ns > before.cpu_ns, "{before:?} {after:?}");
        assert!(super::usage(-1).is_none());
    }
}

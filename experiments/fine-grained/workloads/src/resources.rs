#[cfg(windows)]
pub fn resources() -> Option<(f64, f64)> {
    use windows_sys::Win32::{
        Foundation::FILETIME,
        System::{
            ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2},
            Threading::{GetCurrentProcess, GetProcessTimes},
        },
    };
    let mut mem = PROCESS_MEMORY_COUNTERS_EX2::default();
    let len = size_of_val(&mem) as u32;
    mem.cb = len;
    let [mut a, mut b, mut k, mut u] = [FILETIME::default(); 4];
    // SAFETY: current-process pseudo handle, writable repr(C) buffers, verified size.
    unsafe {
        let p = GetCurrentProcess();
        if K32GetProcessMemoryInfo(p, (&raw mut mem).cast(), len) == 0
            || mem.cb < len
            || GetProcessTimes(p, &mut a, &mut b, &mut k, &mut u) == 0
        {
            return None;
        }
    }
    let ticks = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
    Some((
        mem.PrivateWorkingSetSize as f64 / 1048576.,
        (ticks(k) + ticks(u)) as f64 / 10000.,
    ))
}
#[cfg(not(windows))]
pub fn resources() -> Option<(f64, f64)> {
    None
}

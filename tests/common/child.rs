//! Running one test in a process of its own, and limiting that process's
//! memory so that an allocation inside OpenImageIO fails on demand.

use std::process::Command;

/// Set in the environment of a process started by [`run_alone`].
const ALONE: &str = "OIIO_BIND_TEST_ALONE";

/// Whether this process was started by [`run_alone`].
pub fn is_alone() -> bool {
    std::env::var_os(ALONE).is_some()
}

/// Run the test `name` of this binary in a process of its own, and fail
/// unless it ran there and passed. A shim that lets an exception out ends
/// that process, which fails the calling test and not the whole run.
///
/// The named test returns at once unless [`is_alone`].
pub fn run_alone(name: &str) {
    let exe = std::env::current_exe().expect("the test binary has a path");
    let output = Command::new(exe)
        .args([name, "--exact", "--nocapture", "--test-threads=1"])
        .env(ALONE, "1")
        .output()
        .expect("the child process starts");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{name} ended with {}\nstdout:\n{stdout}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    // A child that matched no test would exit successfully too.
    assert!(
        stdout.contains("1 passed"),
        "the child did not run {name}:\n{stdout}"
    );
}

/// Let this process allocate `headroom` bytes more than it holds now, and no
/// more. A larger request then fails: `std::bad_alloc` in C++, an abort in
/// Rust. The limit cannot be lifted, so only a child process calls this.
///
/// False where the system does not enforce such a limit, as on macOS.
pub fn limit_memory(headroom: usize) -> bool {
    imp::limit_memory(headroom)
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::mem::size_of;

    /// `JOBOBJECT_EXTENDED_LIMIT_INFORMATION`, with the basic limits in line.
    #[repr(C)]
    #[derive(Default)]
    struct JobLimits {
        process_user_time: i64,
        job_user_time: i64,
        flags: u32,
        minimum_working_set: usize,
        maximum_working_set: usize,
        active_processes: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
        io_counters: [u64; 6],
        process_memory: usize,
        job_memory: usize,
        peak_process_memory: usize,
        peak_job_memory: usize,
    }

    /// `PROCESS_MEMORY_COUNTERS`.
    #[repr(C)]
    #[derive(Default)]
    struct MemoryCounters {
        size: u32,
        page_faults: u32,
        working_set: [usize; 2],
        pools: [usize; 4],
        committed: usize,
        peak_committed: usize,
    }

    const EXTENDED_LIMIT_INFORMATION: i32 = 9;
    const LIMIT_PROCESS_MEMORY: u32 = 0x100;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn CreateJobObjectW(security: *const c_void, name: *const u16) -> *mut c_void;
        fn SetInformationJobObject(
            job: *mut c_void,
            class: i32,
            limits: *const JobLimits,
            size: u32,
        ) -> i32;
        fn AssignProcessToJobObject(job: *mut c_void, process: *mut c_void) -> i32;
        fn K32GetProcessMemoryInfo(
            process: *mut c_void,
            counters: *mut MemoryCounters,
            size: u32,
        ) -> i32;
    }

    pub fn limit_memory(headroom: usize) -> bool {
        let size = size_of::<MemoryCounters>() as u32;
        let mut counters = MemoryCounters {
            size,
            ..Default::default()
        };
        // SAFETY: the structures match the Windows declarations, and every
        // pointer is to a live local or null where null is allowed.
        unsafe {
            let process = GetCurrentProcess();
            assert_ne!(K32GetProcessMemoryInfo(process, &mut counters, size), 0);
            let limits = JobLimits {
                flags: LIMIT_PROCESS_MEMORY,
                process_memory: counters.committed + headroom,
                ..Default::default()
            };
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            assert!(!job.is_null(), "no job object");
            let size = size_of::<JobLimits>() as u32;
            let set = SetInformationJobObject(job, EXTENDED_LIMIT_INFORMATION, &limits, size);
            assert_ne!(set, 0, "the job object refused its limits");
            let assigned = AssignProcessToJobObject(job, process);
            assert_ne!(assigned, 0, "the process did not join the job object");
        }
        true
    }
}

#[cfg(target_os = "linux")]
mod imp {
    /// `struct rlimit` on a 64-bit target.
    #[repr(C)]
    struct Limit {
        current: u64,
        maximum: u64,
    }

    const ADDRESS_SPACE: i32 = 9;
    const PAGE_SIZE: i32 = 30;

    extern "C" {
        fn setrlimit(resource: i32, limit: *const Limit) -> i32;
        fn sysconf(name: i32) -> i64;
    }

    pub fn limit_memory(headroom: usize) -> bool {
        let statm = std::fs::read_to_string("/proc/self/statm").expect("statm is readable");
        let pages: u64 = statm
            .split_whitespace()
            .next()
            .and_then(|pages| pages.parse().ok())
            .expect("statm starts with the size in pages");
        // SAFETY: the constants and the structure are the ones glibc declares
        // for 64-bit Linux, and the pointer is to a live local.
        let set = unsafe {
            let bytes = pages * sysconf(PAGE_SIZE) as u64 + headroom as u64;
            let limit = Limit {
                current: bytes,
                maximum: bytes,
            };
            setrlimit(ADDRESS_SPACE, &limit)
        };
        assert_eq!(set, 0, "setrlimit failed");
        true
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    pub fn limit_memory(_headroom: usize) -> bool {
        false
    }
}

//! Running one test in a process of its own, and limiting that process's
//! memory so that an allocation inside OpenImageIO fails on demand.

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use oiio::{algo, ImageBuf, ImageSpec, PixelFormat};

/// Set in the environment of a process started by [`run_alone`].
const ALONE: &str = "OIIO_BIND_TEST_ALONE";

/// How long a child may run. The slowest takes a few seconds, so one that is
/// still there is waiting for something that will not come.
const TIME_LIMIT: Duration = Duration::from_secs(300);

/// Whether this process was started by [`run_alone`].
pub fn is_alone() -> bool {
    std::env::var_os(ALONE).is_some()
}

/// Run the test `name` of this binary in a process of its own, and fail
/// unless it ran there and passed. A shim that lets an exception out ends
/// that process, which fails the calling test and not the whole run. A child
/// that hangs is stopped, and fails it too.
///
/// The named test returns at once unless [`is_alone`].
pub fn run_alone(name: &str) {
    let exe = std::env::current_exe().expect("the test binary has a path");
    let mut child = Command::new(exe)
        .args([name, "--exact", "--nocapture", "--test-threads=1"])
        .env(ALONE, "1")
        // The test runs on a thread of its own, for which glibc reserves a
        // 64 MiB heap. It counts in the size limit_memory starts from, so the
        // child could go on allocating out of it.
        .env("MALLOC_ARENA_MAX", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the child process starts");
    // Read elsewhere, or a child with much to say would wait for a reader.
    let stdout = collect(child.stdout.take().expect("stdout is piped"));
    let stderr = collect(child.stderr.take().expect("stderr is piped"));
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().expect("the child can be waited for") {
            break Some(status);
        }
        if started.elapsed() > TIME_LIMIT {
            child.kill().expect("the child can be stopped");
            child.wait().expect("the child can be waited for");
            break None;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let stdout = stdout.join().expect("stdout is readable");
    let stderr = stderr.join().expect("stderr is readable");
    let ended = match status {
        Some(status) => format!("ended with {status}"),
        None => format!("was stopped after {TIME_LIMIT:?}"),
    };
    assert!(
        status.is_some_and(|status| status.success()),
        "{name} {ended}\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    // A child that matched no test would exit successfully too.
    assert!(
        stdout.contains("1 passed"),
        "the child did not run {name}:\n{stdout}"
    );
}

fn collect(mut pipe: impl Read + Send + 'static) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        pipe.read_to_end(&mut bytes).expect("the pipe is readable");
        String::from_utf8_lossy(&bytes).into_owned()
    })
}

/// Let this process allocate `headroom` bytes more than it holds now, and no
/// more. A larger request then fails: `std::bad_alloc` in C++, an abort in
/// Rust. The limit cannot be lifted, so only a child process calls this.
///
/// On Linux what the process holds is its address space, which includes what
/// the allocator has reserved and not handed out. [`run_alone`] keeps that
/// small, and the larger blocks of it are taken here, so that they do not add
/// to the headroom.
///
/// False where the system does not enforce such a limit, as on macOS. The
/// child then has nothing to check, which this reports.
pub fn limit_memory(headroom: usize) -> bool {
    // OpenImageIO starts its thread pool with the first image large enough to
    // split. With no room for a thread's stack that never returns on Linux, so
    // it is started here.
    let spec = ImageSpec::new(256, 256, 1, PixelFormat::F32).unwrap();
    algo::fill(&mut ImageBuf::new(&spec).unwrap(), &[0.0], None).unwrap();

    let limited = imp::limit_memory(headroom);
    if !limited {
        eprintln!("skipping: this system does not limit a process's memory");
    }
    limited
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
        fn getrlimit(resource: i32, limit: *mut Limit) -> i32;
        fn setrlimit(resource: i32, limit: *const Limit) -> i32;
        fn sysconf(name: i32) -> i64;
        fn malloc(size: usize) -> *mut std::ffi::c_void;
    }

    pub fn limit_memory(headroom: usize) -> bool {
        // SAFETY: the constants, the structure and the functions are the ones
        // glibc declares for 64-bit Linux, and the pointers are to live locals.
        // The blocks are never touched, and never freed.
        unsafe {
            let mut before = Limit {
                current: 0,
                maximum: 0,
            };
            assert_eq!(getrlimit(ADDRESS_SPACE, &mut before), 0);
            // With no room to grow, only what is reserved already is handed out.
            set_limit(0, before.current, before.maximum);
            let mut size = 64 << 20;
            while size >= 64 << 10 {
                // Without the black box the compiler drops the call, takes it to
                // have succeeded, and the loop has no end.
                while !std::hint::black_box(malloc(size)).is_null() {}
                size /= 2;
            }
            set_limit(headroom, before.current, before.maximum);
        }
        true
    }

    /// Limit the address space to `headroom` more than its size, and to no more
    /// than `ceiling`.
    unsafe fn set_limit(headroom: usize, ceiling: u64, maximum: u64) {
        let statm = std::fs::read_to_string("/proc/self/statm").expect("statm is readable");
        let pages: u64 = statm
            .split_whitespace()
            .next()
            .and_then(|pages| pages.parse().ok())
            .expect("statm starts with the size in pages");
        let bytes = pages * sysconf(PAGE_SIZE) as u64 + headroom as u64;
        let limit = Limit {
            current: bytes.min(ceiling),
            maximum,
        };
        let set = setrlimit(ADDRESS_SPACE, &limit);
        assert_eq!(set, 0, "setrlimit failed");
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    pub fn limit_memory(_headroom: usize) -> bool {
        false
    }
}

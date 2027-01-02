//! What keeps a process within bounds, on each system it runs on.

pub use system::{confine, standard_input};

#[cfg(target_os = "linux")]
mod system {
    use std::collections::BTreeMap;
    use std::env::consts::ARCH;
    use std::fs::{self, File};
    use std::io;
    use std::os::fd::AsFd as _;

    use rustix::process::{DumpableBehavior, Resource, Rlimit, set_dumpable_behavior, setrlimit};
    use seccompiler::{
        BackendError, BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCmpOp, SeccompCondition,
        SeccompFilter, SeccompRule, apply_filter,
    };

    /// What a process needs to read and write the files it was given, to use its memory and to
    /// end.
    const ALLOWED: [libc::c_long; 23] = [
        libc::SYS_brk,
        libc::SYS_clock_gettime,
        libc::SYS_close,
        libc::SYS_exit,
        libc::SYS_exit_group,
        libc::SYS_fstat,
        libc::SYS_futex,
        libc::SYS_getrandom,
        libc::SYS_lseek,
        libc::SYS_madvise,
        libc::SYS_mremap,
        libc::SYS_munmap,
        libc::SYS_pread64,
        libc::SYS_read,
        libc::SYS_readv,
        libc::SYS_restart_syscall,
        libc::SYS_rt_sigaction,
        libc::SYS_rt_sigprocmask,
        libc::SYS_rt_sigreturn,
        libc::SYS_sched_yield,
        libc::SYS_sigaltstack,
        libc::SYS_write,
        libc::SYS_writev,
    ];

    /// Bounds what a file can make the process take, in bytes of memory and seconds of
    /// processor time, and what it can do: from then on it only has the files that are open.
    /// It is called before any other thread starts, which would keep its rights. Its end is
    /// expected, so no core is dumped.
    pub fn confine(memory: u64, work: u64) -> io::Result<()> {
        // The second one of the time kills, which would look like a system short of memory.
        for (resource, limit, last) in [
            (Resource::As, memory, memory),
            (Resource::Cpu, work, work + 1),
        ] {
            let limit = Rlimit {
                current: Some(limit),
                maximum: Some(last),
            };
            setrlimit(resource, limit)?;
        }
        // A system short of memory ends it before any other. Where it cannot ask for that, it is
        // no less confined.
        let _ = fs::write("/proc/self/oom_score_adj", "1000");
        set_dumpable_behavior(DumpableBehavior::NotDumpable)?;
        keep_to_open_files()
    }

    /// Refuses the calling thread, and those it starts, all that is not in [`ALLOWED`]: another
    /// file, the network, a new process, or memory that can be run.
    fn keep_to_open_files() -> io::Result<()> {
        let filter = filter().map_err(io::Error::other)?;
        apply_filter(&filter).map_err(io::Error::other)
    }

    fn filter() -> Result<BpfProgram, BackendError> {
        let mut rules: BTreeMap<_, _> = ALLOWED.map(|call| (call, Vec::new())).into();
        // The standard library copies the file it is given, and checks that one is open.
        let commands = [libc::F_DUPFD_CLOEXEC, libc::F_GETFD]
            .map(|command| only_if(1, SeccompCmpOp::Eq, command as u64));
        rules.insert(
            libc::SYS_fcntl,
            commands.into_iter().collect::<Result<_, _>>()?,
        );
        let cannot_run = || only_if(2, SeccompCmpOp::MaskedEq(libc::PROT_EXEC as u64), 0);
        rules.insert(libc::SYS_mmap, vec![cannot_run()?]);
        rules.insert(libc::SYS_mprotect, vec![cannot_run()?]);
        SeccompFilter::new(
            rules,
            SeccompAction::Errno(libc::EPERM as u32),
            SeccompAction::Allow,
            ARCH.try_into()?,
        )?
        .try_into()
    }

    /// Allows a call when its argument at this index compares so with `value`.
    fn only_if(index: u8, how: SeccompCmpOp, value: u64) -> Result<SeccompRule, BackendError> {
        let condition = SeccompCondition::new(index, SeccompCmpArgLen::Dword, how, value)?;
        SeccompRule::new(vec![condition])
    }

    pub fn standard_input() -> io::Result<File> {
        Ok(io::stdin().as_fd().try_clone_to_owned()?.into())
    }

    #[cfg(test)]
    mod tests {
        use std::io::{ErrorKind, Read as _, Write as _};
        use std::net::{TcpStream, UdpSocket};
        use std::os::unix::net::UnixStream;
        use std::process::Command;
        use std::thread;

        use super::*;

        #[test]
        fn only_open_files_are_left() -> Result<(), Box<dyn std::error::Error>> {
            let directory = tempfile::tempdir()?;
            let path = directory.path().join("disc");
            fs::write(&path, vec![7; 1 << 20])?;
            let mut open = File::open(&path)?;
            let mut written = File::create(directory.path().join("answer"))?;
            let refused = |done: Option<ErrorKind>| done == Some(ErrorKind::PermissionDenied);

            thread::scope(|scope| {
                let confined = scope.spawn(|| -> io::Result<()> {
                    keep_to_open_files()?;
                    let mut content = Vec::new();
                    open.read_to_end(&mut content)?;
                    assert_eq!(content.len(), 1 << 20);
                    written.write_all(b"psx")?;

                    assert!(refused(File::open(&path).err().map(|it| it.kind())));
                    assert!(refused(fs::remove_file(&path).err().map(|it| it.kind())));
                    assert!(refused(fs::metadata(&path).err().map(|it| it.kind())));
                    let sockets = [
                        TcpStream::connect("127.0.0.1:9").err(),
                        UdpSocket::bind("127.0.0.1:0").err(),
                        UnixStream::pair().err(),
                    ];
                    for error in sockets {
                        assert!(refused(error.map(|it| it.kind())));
                    }
                    assert!(refused(
                        Command::new("true").spawn().err().map(|it| it.kind())
                    ));
                    // Musl gives another reason.
                    assert!(thread::Builder::new().spawn(|| ()).is_err());
                    Ok(())
                });
                confined
                    .join()
                    .map_err(|_| "it did more than it may")?
                    .map_err(Box::<dyn std::error::Error>::from)
            })?;
            assert_eq!(fs::read(directory.path().join("answer"))?, b"psx");
            Ok(())
        }
    }
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod system {
    use std::ffi::{CStr, c_char, c_int};
    use std::fs::File;
    use std::io;
    use std::os::fd::AsFd as _;
    use std::{process, ptr};

    use libc::{PROC_PIDTASKINFO, proc_pidinfo, proc_taskinfo};
    use rustix::process::{Resource, Rlimit, setrlimit};

    /// From `sandbox.h`: the profile is one of those that the system names.
    const SANDBOX_NAMED: u64 = 1;

    unsafe extern "C" {
        /// The profile of a program that only computes: no service of the system is left to it.
        static kSBXProfilePureComputation: [c_char; 0];

        fn sandbox_init(profile: *const c_char, flags: u64, error: *mut *mut c_char) -> c_int;
        fn sandbox_free_error(error: *mut c_char);
    }

    /// Bounds what a file can make the process take, in bytes of memory and seconds of
    /// processor time, and what it can do: from then on it only has the files that are open.
    pub fn confine(memory: u64, work: u64) -> io::Result<()> {
        // The system counts all that the process has mapped, its own libraries included.
        let most = mapped()?.saturating_add(memory);
        for (resource, limit) in [(Resource::As, most), (Resource::Cpu, work)] {
            let limit = Rlimit {
                current: Some(limit),
                maximum: Some(limit),
            };
            setrlimit(resource, limit)?;
        }
        keep_to_open_files()
    }

    /// The size of all that this process has mapped, in bytes.
    fn mapped() -> io::Result<u64> {
        let id = process::id().cast_signed();
        let size = size_of::<proc_taskinfo>() as c_int;
        // SAFETY: the structure only has numbers, for which zero is a value.
        let mut task: proc_taskinfo = unsafe { std::mem::zeroed() };
        // SAFETY: the pointer and the size are those of the structure that this kind of
        // information fills.
        let written =
            unsafe { proc_pidinfo(id, PROC_PIDTASKINFO, 0, (&raw mut task).cast(), size) };
        if written != size {
            return Err(io::Error::last_os_error());
        }
        Ok(task.pti_virtual_size)
    }

    /// Refuses this process another file, the network and a new process.
    fn keep_to_open_files() -> io::Result<()> {
        let mut error = ptr::null_mut();
        // SAFETY: the profile is a constant text of the system, and the error is written where
        // the last argument points.
        let confined = unsafe {
            sandbox_init(
                (&raw const kSBXProfilePureComputation).cast(),
                SANDBOX_NAMED,
                &raw mut error,
            )
        };
        if confined == 0 {
            return Ok(());
        }
        if error.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: a call that fails leaves a text there, which is given back once read.
        let reason = unsafe { CStr::from_ptr(error) }
            .to_string_lossy()
            .into_owned();
        // SAFETY: as above, and nothing reads it any more.
        unsafe { sandbox_free_error(error) };
        Err(io::Error::other(reason))
    }

    pub fn standard_input() -> io::Result<File> {
        Ok(io::stdin().as_fd().try_clone_to_owned()?.into())
    }

    #[cfg(test)]
    mod tests {
        use std::env;
        use std::fs;
        use std::io::{ErrorKind, Read as _};
        use std::net::{TcpStream, UdpSocket};
        use std::process::{Command, Stdio};

        use super::*;

        type TestResult = Result<(), Box<dyn std::error::Error>>;

        /// All of a process is confined, so the test has one of its own.
        #[test]
        fn only_open_files_are_left() -> TestResult {
            let directory = tempfile::tempdir()?;
            let path = directory.path().join("disc");
            fs::write(&path, vec![7; 1 << 20])?;
            let ended = Command::new(env::current_exe()?)
                .args(["--ignored", "--exact", "--nocapture"])
                .arg("confinement::system::tests::in_a_confined_process")
                .stdin(File::open(&path)?)
                .stdout(Stdio::piped())
                .output()?;
            let said = String::from_utf8_lossy(&ended.stderr);
            assert!(ended.status.success(), "{} {said}", ended.status);
            assert!(String::from_utf8(ended.stdout)?.contains("1 passed"));
            Ok(())
        }

        #[test]
        #[ignore = "confines its process: the test above runs it"]
        fn in_a_confined_process() -> TestResult {
            let program = env::current_exe()?;
            confine(256 << 20, 10)?;
            let mut content = Vec::new();
            standard_input()?.read_to_end(&mut content)?;
            assert_eq!(content.len(), 1 << 20);

            assert!(Vec::<u8>::new().try_reserve_exact(64 << 20).is_ok());
            assert!(Vec::<u8>::new().try_reserve_exact(512 << 20).is_err());

            let refused = [
                ("open", File::open(&program).err()),
                ("create", File::create("/tmp/confined").err()),
                ("connect", TcpStream::connect("127.0.0.1:9").err()),
                ("bind", UdpSocket::bind("127.0.0.1:0").err()),
                ("run", Command::new("/usr/bin/true").spawn().err()),
            ];
            for (what, error) in refused {
                let kind = error.map(|error| error.kind());
                assert_eq!(kind, Some(ErrorKind::PermissionDenied), "{what}");
            }
            Ok(())
        }
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use std::fs::File;
    use std::io;
    use std::os::windows::io::{AsHandle as _, AsRawHandle as _, FromRawHandle as _, OwnedHandle};
    use std::ptr;

    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
        JOB_OBJECT_LIMIT_PROCESS_TIME, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JobObjectExtendedLimitInformation, SetInformationJobObject,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    /// The unit of the times of Windows, 100 nanoseconds, in a second.
    const TICKS: i64 = 10_000_000;

    /// Bounds what a file can make the process take, in bytes of memory and seconds of
    /// processor time.
    pub fn confine(memory: u64, work: u64) -> io::Result<()> {
        // SAFETY: both arguments may be null, for a job without a name or special rights.
        let job = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
        if job.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the handle was just made, and nothing else owns it.
        let job = unsafe { OwnedHandle::from_raw_handle(job) };
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags =
            JOB_OBJECT_LIMIT_PROCESS_MEMORY | JOB_OBJECT_LIMIT_PROCESS_TIME;
        limits.BasicLimitInformation.PerProcessUserTimeLimit =
            i64::try_from(work).map_or(i64::MAX, |work| work.saturating_mul(TICKS));
        limits.ProcessMemoryLimit = usize::try_from(memory).unwrap_or(usize::MAX);
        // SAFETY: the handle is that of a job, and the pointer and the size are those of the
        // structure that this class of information takes.
        let set = unsafe {
            SetInformationJobObject(
                job.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            )
        };
        // SAFETY: the first handle is that of a job, and the second always stands for this
        // process. The job lasts as long as its process, whatever becomes of the handle.
        if set == 0
            || unsafe { AssignProcessToJobObject(job.as_raw_handle(), GetCurrentProcess()) } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub fn standard_input() -> io::Result<File> {
        Ok(io::stdin().as_handle().try_clone_to_owned()?.into())
    }
}

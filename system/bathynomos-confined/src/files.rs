//! What a process that plays sound or films keeps of the system: it needs its devices and
//! its services, which [`confine`](crate::confine) refuses, but no file of the player.

use std::env::consts::ARCH;
use std::io;

use landlock::{
    ABI, Access as _, AccessFs, AccessNet, Ruleset, RulesetAttr as _, RulesetCreatedAttr as _,
    RulesetError, RulesetStatus, Scope, path_beneath_rules,
};
use seccompiler::{
    BackendError, BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCmpOp, SeccompCondition,
    SeccompFilter, SeccompRule, apply_filter,
};

/// What the rules are made of. An older kernel enforces those that it knows.
const RULES: ABI = ABI::V6;
/// Libraries and their settings, and what the system tells of itself.
const READ: [&str; 6] = ["/etc", "/lib", "/lib64", "/proc", "/sys", "/usr"];
/// Devices, and the memory that is shared with the service of the sound.
const USED: &str = "/dev";

/// Gives up the files of the player, the network, other programs and signals to those that
/// run, for the calling thread and those that it starts: it is called before any other does.
/// The files that are open stay so, and the services that listen at a path, as that of the
/// sound, are in reach. Returns whether the kernel protects the files, which an old one does
/// not.
pub fn leave_files() -> io::Result<bool> {
    let is_enforced = restrict_files().map_err(io::Error::other)?;
    let filter = without_network().map_err(io::Error::other)?;
    apply_filter(&filter).map_err(io::Error::other)?;
    Ok(is_enforced)
}

/// Refuses every socket but those of this machine, which Landlock only does for TCP.
fn without_network() -> Result<BpfProgram, BackendError> {
    let other = SeccompCondition::new(
        0,
        SeccompCmpArgLen::Dword,
        SeccompCmpOp::Ne,
        libc::AF_UNIX as u64,
    )?;
    let refused = [
        (libc::SYS_socket, vec![SeccompRule::new(vec![other])?]),
        // It makes sockets too, out of sight of these rules.
        (libc::SYS_io_uring_setup, Vec::new()),
    ];
    SeccompFilter::new(
        refused.into(),
        SeccompAction::Allow,
        SeccompAction::Errno(libc::EACCES as u32),
        ARCH.try_into()?,
    )?
    .try_into()
}

fn restrict_files() -> Result<bool, RulesetError> {
    let read = AccessFs::ReadFile | AccessFs::ReadDir;
    let used = read | AccessFs::WriteFile | AccessFs::IoctlDev;
    let used = used | AccessFs::MakeReg | AccessFs::RemoveFile | AccessFs::Truncate;
    let status = Ruleset::default()
        .handle_access(AccessFs::from_all(RULES))?
        .handle_access(AccessNet::from_all(RULES))?
        .scope(Scope::from_all(RULES))?
        .create()?
        .add_rules(path_beneath_rules(READ, read))?
        .add_rules(path_beneath_rules([USED], used))?
        .restrict_self()?;
    Ok(status.ruleset != RulesetStatus::NotEnforced)
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};
    use std::io::{ErrorKind, Read as _};
    use std::net::{TcpStream, UdpSocket};
    use std::os::unix::net::UnixStream;
    use std::process::Command;
    use std::thread;

    use super::*;

    #[test]
    fn only_the_system_and_open_files_are_left() -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("song");
        fs::write(&path, "sound")?;
        let mut open = File::open(&path)?;
        let refused = |error: Option<io::Error>| {
            error.map(|it| it.kind()) == Some(ErrorKind::PermissionDenied)
        };
        let mut confined = || -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            let is_enforced = leave_files()?;
            assert!(refused(TcpStream::connect("127.0.0.1:9").err()));
            assert!(refused(UdpSocket::bind("127.0.0.1:0").err()));
            UnixStream::pair()?;
            if !is_enforced {
                return Ok(());
            }
            let mut content = String::new();
            open.read_to_string(&mut content)?;
            assert_eq!(content, "sound");
            assert!(fs::read_dir("/etc")?.count() > 0);
            assert!(refused(File::open(&path).err()));
            assert!(refused(fs::write(directory.path().join("other"), "").err()));
            assert!(refused(Command::new("true").spawn().err()));
            Ok(())
        };
        thread::scope(|scope| scope.spawn(&mut confined).join())
            .map_err(|_| "it did more than it may")?
            .map_err(|error| error.to_string().into())
    }
}

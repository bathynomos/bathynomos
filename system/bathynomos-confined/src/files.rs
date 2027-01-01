//! What a process that plays sound or films keeps of the system: it needs its devices and
//! its services, which [`confine`](crate::confine) refuses, but no file of the player.

use landlock::{
    ABI, Access as _, AccessFs, AccessNet, Ruleset, RulesetAttr as _, RulesetCreatedAttr as _,
    RulesetError, RulesetStatus, path_beneath_rules,
};

/// What the rules are made of. An older kernel enforces those that it knows.
const RULES: ABI = ABI::V5;
/// Libraries and their settings, and what the system tells of itself.
const READ: [&str; 6] = ["/etc", "/lib", "/lib64", "/proc", "/sys", "/usr"];
/// Devices, and the memory that is shared with the service of the sound.
const USED: &str = "/dev";

/// Gives up the files of the player, the network and other programs, for the calling thread
/// and those that it starts: it is called before any other does. The files that are open stay
/// so. Returns whether the kernel enforces it, which an old one does not.
pub fn leave_files() -> Result<bool, RulesetError> {
    let read = AccessFs::ReadFile | AccessFs::ReadDir;
    let used = read | AccessFs::WriteFile | AccessFs::IoctlDev;
    let used = used | AccessFs::MakeReg | AccessFs::RemoveFile | AccessFs::Truncate;
    let status = Ruleset::default()
        .handle_access(AccessFs::from_all(RULES))?
        .handle_access(AccessNet::from_all(RULES))?
        .create()?
        .add_rules(path_beneath_rules(READ, read))?
        .add_rules(path_beneath_rules([USED], used))?
        .restrict_self()?;
    Ok(status.ruleset != RulesetStatus::NotEnforced)
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};
    use std::io::{self, ErrorKind, Read as _};
    use std::net::TcpStream;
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
            if !leave_files()? {
                return Ok(());
            }
            let mut content = String::new();
            open.read_to_string(&mut content)?;
            assert_eq!(content, "sound");
            assert!(fs::read_dir("/etc")?.count() > 0);
            assert!(refused(File::open(&path).err()));
            assert!(refused(fs::write(directory.path().join("other"), "").err()));
            assert!(refused(Command::new("true").spawn().err()));
            // Kernels before 6.7 do not know the network.
            let connected = TcpStream::connect("127.0.0.1:9").err().map(|it| it.kind());
            assert!(matches!(
                connected,
                Some(ErrorKind::PermissionDenied | ErrorKind::ConnectionRefused)
            ));
            Ok(())
        };
        thread::scope(|scope| scope.spawn(&mut confined).join())
            .map_err(|_| "it did more than it may")?
            .map_err(|error| error.to_string().into())
    }
}

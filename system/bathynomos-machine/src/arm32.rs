//! Whether the processor runs 32-bit ARM code in a virtual machine.

use std::fs::File;
use std::path::Path;

use nix::sys::personality::{self, Persona};

/// The personality of a 32-bit program, `PER_LINUX32`.
const LINUX32: Persona = Persona::from_bits_retain(8);

/// Whether a program can make a virtual machine with `kvm` that runs such code.
pub fn runs(kvm: &Path) -> bool {
    cfg!(target_arch = "aarch64") && opens(kvm) && takes_32_bit_programs()
}

fn opens(device: &Path) -> bool {
    File::options().read(true).write(true).open(device).is_ok()
}

/// On 64-bit ARM, the kernel refuses this personality when its processors run 64-bit code only.
fn takes_32_bit_programs() -> bool {
    let Ok(before) = personality::set(LINUX32) else {
        return false;
    };
    if let Err(error) = personality::set(before) {
        tracing::warn!(%error, "cannot put the personality back");
    }
    true
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io;

    use super::*;

    #[test]
    fn a_machine_without_the_device_runs_none() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let device = dir.path().join("kvm");
        assert!(!opens(&device));
        assert!(!runs(&device));
        fs::write(&device, "")?;
        assert!(opens(&device));
        Ok(())
    }

    #[test]
    fn the_personality_is_put_back() -> io::Result<()> {
        let personality = || fs::read_to_string("/proc/thread-self/personality");
        let before = personality()?;
        takes_32_bit_programs();
        assert_eq!(personality()?, before);
        Ok(())
    }
}

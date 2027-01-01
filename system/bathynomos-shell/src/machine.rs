//! What the console can run, and how: the report of `bathynomos-machine`, held against what the
//! engines need ([ADR 0048](../../../docs/adr/0048-what-a-machine-can-run.md), "Facts").

use bathynomos_games::{Engine, Engines, SystemId};
use bathynomos_machine_report::Machine;
use tracing::{error, info};

use crate::engines::InUse;
use crate::files;
use crate::state::Input;

/// Reports what this machine can run, as soon as it is known and each time it is asked again,
/// which follows a start of the compositor.
pub async fn watch(engines: InUse, tell: impl Fn(Input)) {
    let followed = match Machine::report() {
        Ok(path) => files::follow(&path, || report(&engines.get(), &tell)).await,
        Err(error) => Err(error.into()),
    };
    if let Err(error) = followed {
        error!("cannot follow what the machine can run: {error:#}");
    }
}

/// This machine, as far as it is known.
fn known() -> Machine {
    Machine::read()
        .inspect_err(|error| info!(%error, "nothing is known of the machine"))
        .unwrap_or_default()
}

/// Whether `machine` can run the code of some games on its processor itself: an engine in use
/// does so, for 32-bit ARM code.
fn can_run_directly(engines: &Engines, machine: &Machine) -> bool {
    let mut in_use = engines
        .systems()
        .filter_map(|system| engines.for_system(system));
    machine.runs_arm32 == Some(true) && in_use.any(Engine::runs_directly)
}

/// The systems whose games run on this console.
pub fn runs(engines: &Engines) -> Vec<SystemId> {
    let beyond = engines.beyond(&known());
    let systems = engines.systems();
    systems.filter(|system| !beyond.contains(system)).collect()
}

/// Reports the systems of `engines` beyond this machine, and whether it can run games directly.
pub fn report(engines: &Engines, tell: &impl Fn(Input)) {
    let machine = known();
    let beyond = engines.beyond(&machine);
    if !beyond.is_empty() {
        info!(
            ?beyond,
            "the machine lacks what the engines of these systems need"
        );
    }
    tell(Input::Beyond(beyond));
    tell(Input::CanRunDirectly(can_run_directly(engines, &machine)));
}

#[cfg(test)]
mod tests {
    use std::{fs, io};

    use super::*;

    #[test]
    fn games_run_directly_with_an_engine_and_a_processor_that_can() -> io::Result<()> {
        let engines = |argument: &str| {
            let dir = tempfile::tempdir()?;
            let manifest = format!("systems = [\"gba\"]\nexec = [\"/bin/e\", \"{argument}\"]\n");
            fs::write(dir.path().join("e.toml"), manifest)?;
            Engines::load(dir.path())
        };
        let (able, other) = (engines("{run_directly}")?, engines("{content}")?);
        let machine = |runs_arm32| Machine {
            runs_arm32,
            ..Machine::default()
        };
        assert!(can_run_directly(&able, &machine(Some(true))));
        assert!(!can_run_directly(&able, &machine(Some(false))));
        assert!(!can_run_directly(&able, &machine(None)));
        assert!(!can_run_directly(&other, &machine(Some(true))));
        Ok(())
    }
}

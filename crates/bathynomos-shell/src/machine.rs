//! What the console cannot run: the report of `bathynomos-machine`, held against what the engines
//! need ([ADR 0048](../../../docs/adr/0048-what-a-machine-can-run.md), "Facts").

use bathynomos_games::Engines;
use bathynomos_machine_report::Machine;
use tracing::{error, info};

use crate::files;
use crate::state::Input;

/// Reports the systems beyond this machine, as soon as it is known and each time it is asked
/// again, which follows a start of the compositor.
pub async fn watch(engines: Engines, report: impl Fn(Input)) {
    let followed = match Machine::report() {
        Ok(path) => {
            files::follow(&path, || {
                let machine = Machine::read()
                    .inspect_err(|error| info!(%error, "nothing is known of the machine"));
                let beyond =
                    machine.map_or_else(|_| Vec::new(), |machine| engines.beyond(&machine));
                if !beyond.is_empty() {
                    info!(
                        ?beyond,
                        "the machine lacks what the engines of these systems need"
                    );
                }
                report(Input::Beyond(beyond));
            })
            .await
        }
        Err(error) => Err(error.into()),
    };
    if let Err(error) = followed {
        error!("cannot follow what the machine can run: {error:#}");
    }
}

//! Running a program that asks something to the other machines of the home network, in a
//! unit of its own ([ADR 0066](../../../docs/adr/0066-games-of-a-computer.md)).

use std::os::fd::OwnedFd;
use std::path::Path;
use std::time::Duration;

use crate::games::{AbandonedUnit, Games, Result, absolute_utf8};
use crate::unit::{InquiryPlan, Termination, UnitName};

/// What to run, and all that it can reach but the network.
#[derive(Debug)]
pub struct Inquiry<'a> {
    /// Absolute path of the program.
    pub program: &'a Path,
    pub arguments: Vec<String>,
    /// Absolute path of the directory that it reads, if it needs one.
    pub reads: Option<&'a Path>,
    /// Absolute path of the directory that it writes in, if it needs one.
    pub writes: Option<&'a Path>,
    /// Receives what it writes on its standard output. The service manager may hold it for a
    /// while after the end of the program.
    pub answers: OwnedFd,
    /// The unit is killed when it lasts longer.
    pub limit: Duration,
}

impl Games {
    /// Runs an inquiry to its end, and says how its program ended. When the future is
    /// dropped, the unit is killed in the background.
    pub async fn inquire(&self, inquiry: Inquiry<'_>) -> Result<Termination> {
        let program = absolute_utf8(inquiry.program)?;
        let unit = UnitName::generate_inquiry();
        let properties = InquiryPlan {
            program,
            command: std::iter::once(program.to_owned())
                .chain(inquiry.arguments)
                .collect(),
            reads: inquiry.reads.map(absolute_utf8).transpose()?,
            writes: inquiry.writes.map(absolute_utf8).transpose()?,
            answers: inquiry.answers,
            limit: inquiry.limit,
            paths: self.paths(),
        }
        .properties();
        let mut abandoned = AbandonedUnit::new(self, &unit);
        let run = async {
            let handle = self.start_unit(&unit, &properties, None).await?;
            handle.terminated().await
        };
        let outcome = run.await;
        if outcome.is_err() {
            self.end_unit(&unit).await;
        }
        abandoned.unit = None;
        outcome
    }
}

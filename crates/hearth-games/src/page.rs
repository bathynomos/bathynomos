//! A page of the web in front of the player, in a unit of its own (`protocols/web.md`).

use std::io;
use std::sync::Arc;

use hearth_web::{Outcome, Request};

use crate::Exit;
use crate::games::{AbandonedUnit, Error, Games, Result, UnitHandle};
use crate::lines::{Lines, memory_file};
use crate::security_context::ProgramKind;
use crate::unit::{PagePlan, UnitName};

/// The `app_id` of the page's security context.
const APP_ID: &str = "web";

/// A page that the player sees. Clones share its unit, which goes on when they are dropped:
/// [`close`](Self::close) ends it.
#[derive(Clone, Debug)]
pub struct OpenPage(Arc<UnitHandle>);

impl OpenPage {
    /// The unit's name, also the instance id of its Wayland security context.
    pub fn unit(&self) -> &UnitName {
        self.0.name()
    }

    /// Freezes it. [`Error::Ended`] if it ended instead.
    pub async fn pause(&self) -> Result<()> {
        self.0.freeze().await
    }

    /// Thaws it. [`Error::Ended`] if it ended instead.
    pub async fn resume(&self) -> Result<()> {
        self.0.thaw().await
    }

    /// Kills it, frozen or not; its [`PageOutcome`] then fails.
    pub async fn close(&self) -> Result<()> {
        self.0.kill().await
    }
}

/// How a page ends.
#[derive(Debug)]
pub struct PageOutcome {
    unit: Arc<UnitHandle>,
    said: Lines,
}

impl PageOutcome {
    /// Waits until the page ends; `None` when its window was closed. It fails with
    /// [`Error::PageFailed`] when its unit was killed.
    pub async fn wait(mut self) -> Result<Option<Outcome>> {
        let said = self.said.next().await?;
        match self.unit.ended().await? {
            Exit::Normal => {}
            exit => return Err(Error::PageFailed(exit)),
        }
        said.map(|line| serde_json::from_slice(&line).map_err(|_| Error::PageAnswer))
            .transpose()
    }
}

impl Games {
    /// Shows a page of the web in front of the player, who has a pointer there, and returns
    /// once its unit runs. The shell keeps it apart from any game, of which one at most is in
    /// front.
    pub async fn open_page(&self, request: &Request) -> Result<(OpenPage, PageOutcome)> {
        let request = serde_json::to_vec(request).map_err(io::Error::from)?;
        let unit = UnitName::generate_installation();
        let (output, answers) = io::pipe()?;
        let properties = PagePlan {
            unit: &unit,
            input: memory_file(&request)?.into(),
            output: answers.into(),
            paths: self.paths(),
        }
        .properties();
        let said = Lines::new(output)?;
        let context = self
            .security_context(ProgramKind::WithPointer, APP_ID, &unit)
            .await?;
        let mut abandoned = AbandonedUnit::new(self, &unit);
        let started = self.start_unit(&unit, &properties, Some(context)).await;
        if started.is_err() {
            self.end_unit(&unit).await;
        }
        abandoned.unit = None;
        let unit = Arc::new(started?);
        Ok((OpenPage(Arc::clone(&unit)), PageOutcome { unit, said }))
    }
}

//! A page of the web, shown by the installed `hearth-web`, or by what stands for it in CI.

use std::time::Duration;

use hearth_web::{Answer, Failure, Outcome as Answered, Request};

use super::{Outcome, Run, fail, within};

/// The `app_id` of the security context of a page.
pub const PAGE_ID: &str = "web";

/// More than it takes to join a network and to start what shows a page.
const PATIENCE: Duration = Duration::from_secs(20);

impl Run {
    pub(super) async fn pages(&mut self) {
        let outcome = self.unreachable().await;
        self.record("page-unreachable", outcome);
        self.clean_up();
    }

    /// Opens a page that no server has.
    async fn unreachable(&self) -> Outcome {
        let request = Request {
            page: "https://hearth.invalid/".parse().map_err(fail)?,
            hosts: vec!["hearth.invalid".to_owned()],
            answer_page: "https://hearth.invalid/signed-in".parse().map_err(fail)?,
            answer: Answer::Parameter("code".to_owned()),
            language: "fr".to_owned(),
        };
        let (_page, outcome) = within(PATIENCE, self.games.open_page(&request))
            .await?
            .map_err(fail)?;
        match within(PATIENCE, outcome.wait()).await?.map_err(fail)? {
            Some(Answered::Failed(Failure::Unreachable)) => self.no_unit_left(),
            outcome => Err(format!("the page gave {outcome:?}")),
        }
    }
}

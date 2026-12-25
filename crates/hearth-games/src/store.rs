//! One request to the program of a store, in a unit of its own (`protocols/store.md`).

use std::io;
use std::path::Path;
use std::pin::pin;

use futures_util::future::{self, Either};
use futures_util::{Stream, StreamExt as _};

use crate::games::{AbandonedUnit, Error, Games, Result, absolute_utf8};
use crate::lines::{Lines, memory_file};
use crate::unit::{InstallationPlan, StoreDirectories, UnitName};
use crate::{Engine, Exit};

/// What a store is asked. All paths are absolute.
#[derive(Clone, Copy, Debug)]
pub struct StoreRequest<'a> {
    pub engine: &'a Engine,
    /// The recipe of the store, in `content_dir`.
    pub content: &'a Path,
    /// The directory of what is installed.
    pub content_dir: &'a Path,
    /// The directory of what the store keeps, which it writes in.
    pub state_dir: &'a Path,
    /// The directory of the request, which it writes in.
    pub request_dir: &'a Path,
    /// The files of the game that the request updates. The program finds them in `game`, in the
    /// directory of the request, which holds only what it changes there, as the upper layer of
    /// an overlay. They stay as they are.
    pub updated: Option<&'a Path>,
    /// What the program reads.
    pub text: &'a [u8],
}

/// What becomes of a program that runs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pace {
    Run,
    /// It stays where it is, and is told nothing.
    Freeze,
    /// It is killed.
    Stop,
}

impl Games {
    /// Has the program of a store answer a request, to its end, and calls `answered` with each
    /// line. It runs until `pace` says otherwise; [`Pace::Stop`] fails with
    /// [`Error::Cancelled`]. If the future is dropped, the unit is killed in the background.
    pub async fn ask_store(
        &self,
        request: StoreRequest<'_>,
        mut answered: impl FnMut(&[u8]),
        pace: impl Stream<Item = Pace>,
    ) -> Result<()> {
        let StoreRequest {
            engine,
            content,
            content_dir,
            state_dir,
            request_dir,
            updated,
            text,
        } = request;
        let content_dir = absolute_utf8(content_dir)?;
        let directories = StoreDirectories {
            state: absolute_utf8(state_dir)?,
            request: absolute_utf8(request_dir)?,
            updated: updated.map(absolute_utf8).transpose()?,
        };
        let (program, command) = engine
            .answer_command(absolute_utf8(content)?, content_dir, directories)
            .ok_or_else(|| Error::RunsNoStore(engine.id().to_owned()))?;
        let unit = UnitName::generate_installation();
        let (output, answers) = io::pipe()?;
        let properties = InstallationPlan::for_store(
            &unit,
            program,
            command,
            content_dir,
            directories,
            (memory_file(text)?.into(), answers.into()),
            self.paths(),
        )
        .properties();
        let mut lines = Lines::new(output)?;

        let mut abandoned = AbandonedUnit::new(self, &unit);
        let run = async {
            let handle = self.start_unit(&unit, &properties, None).await?;
            // They hold the end of the pipe that the program writes to.
            drop(properties);
            let mut ended = pin!(handle.ended());
            let mut pace = pin!(pace.chain(futures_util::stream::pending()));
            let mut is_open = true;
            let mut is_frozen = false;
            loop {
                let heard = pin!(if is_open {
                    Either::Left(lines.next())
                } else {
                    Either::Right(future::pending())
                });
                // The first that is ready goes first: a program that never stops speaking
                // keeps neither its end nor its pace from being seen.
                let news = future::select(pace.next(), heard);
                match future::select(ended.as_mut(), news).await {
                    Either::Left((exit, _)) => return exit,
                    Either::Right((Either::Left((Some(Pace::Stop), _)), _)) => {
                        return Err(Error::Cancelled);
                    }
                    Either::Right((Either::Left((pace, _)), _)) => {
                        let freezes = pace == Some(Pace::Freeze);
                        if freezes != is_frozen {
                            let done = if freezes {
                                handle.freeze().await
                            } else {
                                handle.thaw().await
                            };
                            match done {
                                Err(Error::Ended(exit)) => return Ok(exit),
                                done => done?,
                            }
                            is_frozen = freezes;
                        }
                    }
                    Either::Right((Either::Right((line, _)), _)) => match line? {
                        Some(line) => answered(&line),
                        None => is_open = false,
                    },
                }
            }
        };
        let outcome = run.await;
        if outcome.is_err() {
            self.end_unit(&unit).await;
        }
        abandoned.unit = None;
        let exit = outcome?;
        while let Some(line) = lines.left()? {
            answered(&line);
        }
        match exit {
            Exit::Normal => Ok(()),
            exit => Err(Error::InstallationFailed(exit)),
        }
    }
}

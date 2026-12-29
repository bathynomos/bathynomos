//! How the engine ends: the statuses of `protocols/engine-manifest.md`.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    /// The unit is stopped. The game stays open on the computer, unless the player closed it.
    Stopped,
    /// The game ended by itself.
    Ended,
    Failure,
    Content,
    Gpu,
    WaylandLost,
    Unreachable,
    NotPaired,
    NotShown,
    Lost,
    ClosedMeanwhile,
    OtherGame,
}

impl Exit {
    pub fn status(self) -> u8 {
        match self {
            Self::Stopped | Self::Ended => 0,
            Self::Failure => 1,
            Self::Content => 2,
            Self::Gpu => 4,
            Self::WaylandLost => 6,
            Self::Unreachable => 9,
            Self::NotPaired => 10,
            Self::NotShown => 11,
            Self::Lost => 12,
            Self::ClosedMeanwhile => 13,
            Self::OtherGame => 14,
        }
    }
}

/// An engine that cannot start.
pub struct Failure {
    pub exit: Exit,
    pub error: anyhow::Error,
}

pub trait ExitContext<T> {
    fn or_exit(self, exit: Exit) -> Result<T, Failure>;
}

impl<T, E: Into<anyhow::Error>> ExitContext<T> for Result<T, E> {
    fn or_exit(self, exit: Exit) -> Result<T, Failure> {
        self.map_err(|error| Failure {
            exit,
            error: error.into(),
        })
    }
}

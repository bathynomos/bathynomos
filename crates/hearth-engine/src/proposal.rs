//! The saves that an app proposes for games of the player, as
//! `org.hearth.Game1` hands them over.

/// Saves to put in place together, or not at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proposal {
    /// From 1, never the same twice in the life of an engine.
    pub number: u64,
    /// The id of each game, and the new content of its save memory.
    pub saves: Vec<(String, Vec<u8>)>,
}

/// Why the saves of a proposal were not kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The app was not given one of the games, or no longer has it.
    Access,
    /// The save of a game is no longer the one that the app has.
    Changed,
    /// A save does not have the size of the one it replaces.
    Size,
    /// The storage is full or the quota is used up.
    NoSpace,
    /// Any other cause.
    Failed,
}

impl Refusal {
    const ALL: [Refusal; 5] = [
        Refusal::Access,
        Refusal::Changed,
        Refusal::Size,
        Refusal::NoSpace,
        Refusal::Failed,
    ];

    /// Its name for the app, which is also that of the shell.
    pub fn as_str(self) -> &'static str {
        match self {
            Refusal::Access => "access",
            Refusal::Changed => "changed",
            Refusal::Size => "size",
            Refusal::NoSpace => "no-space",
            Refusal::Failed => "failed",
        }
    }

    pub(crate) fn parse(value: &str) -> Option<Refusal> {
        Refusal::ALL
            .into_iter()
            .find(|refusal| refusal.as_str() == value)
    }
}

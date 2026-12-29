//! The ball of the logo around a sleep: its eye shuts before the displays turn off, and
//! opens before the picture comes back (`docs/design/lifecycle.md`, "Sleep and wake").

/// How long the eye takes to shut, and to open.
pub(super) const EYE_MS: u64 = 500;

/// What the eye does over the picture.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum EyePhase {
    /// It does not show.
    #[default]
    Away,
    Shuts,
    /// Asleep, the displays off or about to be.
    Shut,
    Opens,
}

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct SleepEye {
    phase: EyePhase,
    /// When it has shut or opened.
    due_ms: Option<u64>,
}

impl SleepEye {
    pub(super) fn phase(self) -> EyePhase {
        self.phase
    }

    pub(super) fn next_deadline_ms(self) -> Option<u64> {
        self.due_ms
    }

    /// Whether the picture under it waits.
    pub(super) fn is_moving(self) -> bool {
        self.due_ms.is_some()
    }

    /// The console goes to sleep; `seen` while its displays are lit.
    pub(super) fn sleep(&mut self, now_ms: u64, seen: bool) {
        *self = if seen {
            Self {
                phase: EyePhase::Shuts,
                due_ms: Some(now_ms + EYE_MS),
            }
        } else {
            Self {
                phase: EyePhase::Shut,
                due_ms: None,
            }
        };
    }

    /// The console wakes: an eye that a sleep left opens.
    pub(super) fn wake(&mut self, now_ms: u64) {
        if self.phase != EyePhase::Away {
            *self = Self {
                phase: EyePhase::Opens,
                due_ms: Some(now_ms + EYE_MS),
            };
        }
    }

    pub(super) fn take_away(&mut self) {
        *self = Self::default();
    }

    /// Returns the phase that it reaches once it has shut or opened.
    pub(super) fn tick(&mut self, now_ms: u64) -> Option<EyePhase> {
        self.due_ms.take_if(|due| now_ms >= *due)?;
        self.phase = if self.phase == EyePhase::Shuts {
            EyePhase::Shut
        } else {
            EyePhase::Away
        };
        Some(self.phase)
    }
}

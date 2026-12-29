//! What a player's devices share without ever asking: a favourite, a layout, a name.

use serde::{Deserialize, Serialize};

use crate::revision::{Relation, Revision};

/// A value, and which one of it this is.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Shared<T> {
    pub value: T,
    #[serde(flatten)]
    pub revision: Revision,
}

impl<T: Clone> Shared<T> {
    /// What two devices both end with, whichever merges first: one of the two, with its own id,
    /// so that an id never names two values. When both changed the value, one that `prevails`
    /// is kept over one that does not. Otherwise it is that of the smaller id: arbitrary, and
    /// the same everywhere. Any number of devices that go on merging two by two end with the
    /// same one: once each value has the others among its ancestors, only this order counts.
    #[must_use]
    pub fn merged(&self, other: &Self, prevails: impl Fn(&T) -> bool) -> Self {
        let is_self = match self.revision.relation(&other.revision) {
            Relation::Same | Relation::Newer => true,
            Relation::Older => false,
            Relation::Apart => match (prevails(&self.value), prevails(&other.value)) {
                (true, false) => true,
                (false, true) => false,
                _ => self.revision.id < other.revision.id,
            },
        };
        let (kept, left) = if is_self {
            (self, other)
        } else {
            (other, self)
        };
        Self {
            value: kept.value.clone(),
            revision: kept.revision.over(&left.revision),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::*;

    fn after(parent: &Revision, value: bool) -> io::Result<Shared<bool>> {
        Ok(Shared {
            value,
            revision: Revision::from_all([parent])?,
        })
    }

    #[test]
    fn the_later_value_wins() -> io::Result<()> {
        let first = after(&Revision::from_all([])?, true)?;
        let second = after(&first.revision, false)?;
        assert_eq!(first.merged(&second, |_| false), second);
        assert_eq!(second.merged(&first, |_| false), second);
        Ok(())
    }

    /// Three devices that each merged two of the values, in every order of their ids.
    #[test]
    fn three_devices_end_with_the_same_value() -> io::Result<()> {
        for _ in 0..200 {
            let first = after(&Revision::from_all([])?, true)?;
            let later = after(&first.revision, false)?;
            let apart = after(&Revision::from_all([])?, false)?;
            let one = |a: &Shared<bool>, b: &Shared<bool>| a.merged(b, |value| *value);
            let mut devices = [
                one(&first, &apart),
                one(&later, &apart),
                one(&first, &later),
            ];
            for _ in 0..3 {
                for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                    let merged = one(&devices[a], &devices[b]);
                    assert_eq!(merged, one(&devices[b], &devices[a]));
                    devices[a] = merged.clone();
                    devices[b] = merged;
                }
            }
            assert_eq!(devices[0], devices[1]);
            assert_eq!(devices[1], devices[2]);
        }
        Ok(())
    }

    #[test]
    fn a_tie_ends_the_same_on_both_sides() -> io::Result<()> {
        let first = Revision::from_all([])?;
        let (yes, no) = (after(&first, true)?, after(&first, false)?);
        let merged = yes.merged(&no, |_| false);
        assert_eq!(merged, no.merged(&yes, |_| false));
        assert_eq!(merged.value, yes.revision.id < no.revision.id);
        // Each merges in its turn, and the second one reads what the first one already holds.
        for (yes, no) in [(&yes, &no), (&after(&first, true)?, &after(&first, false)?)] {
            let merged = yes.merged(no, |value| *value);
            assert!(merged.value);
            assert_eq!(merged.revision.id, yes.revision.id);
            assert_eq!(no.merged(yes, |value| *value), merged);
            assert_eq!(no.merged(&merged, |value| *value), merged);
        }
        Ok(())
    }
}

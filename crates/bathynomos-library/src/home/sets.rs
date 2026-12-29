//! Games on discs that have another id on another console
//! ([ADR 0046](../../../../docs/adr/0046-saves-and-profiles-across-consoles.md#what-a-save-can-be-read-by)):
//! a set that completed a game here kept the id of that one, and has that of all its discs
//! where it was imported whole.

use std::cmp::Reverse;
use std::collections::HashMap;

use bathynomos_games::GameId;

use crate::discs;
use crate::library::{Library, Result};

/// The ids that the games of this console may have on others, each with the one it has here.
#[derive(Default)]
pub(super) struct OtherIds(HashMap<GameId, GameId>);

impl OtherIds {
    /// The id that this console has for `game`: its own for one that it does not know.
    pub fn here(&self, game: &GameId) -> GameId {
        self.0.get(game).copied().unwrap_or(*game)
    }
}

impl Library {
    pub(super) fn other_ids(&self) -> Result<OtherIds> {
        let mut discs = Vec::new();
        for system in discs::SYSTEMS {
            discs.extend(self.disc_games(system)?);
        }
        let mut ids = HashMap::new();
        let mut ranked = Vec::new();
        for (id, digests) in &discs {
            // A game known by its own id is that one.
            ids.insert(*id, *id);
            ranked.push((
                !self.is_in_library(id)?,
                Reverse(digests.len()),
                id,
                digests,
            ));
        }
        ranked.sort_by_key(|(is_away, count, id, _)| (*is_away, *count, id.to_string()));
        for (_, _, id, digests) in ranked {
            // The id of a disc of one file is the digest of that file.
            let discs = digests.iter().map(|digest| GameId::from_digest(*digest));
            let whole = GameId::of_files(digests.iter().copied().collect());
            for other in discs.chain([whole]) {
                ids.entry(other).or_insert(*id);
            }
        }
        Ok(OtherIds(ids))
    }
}

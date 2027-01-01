//! Which book each file is.
//!
//! The content decides first: a digest that a book once had is that book, wherever its file is
//! now. A content that was never seen, where a book was, is that book completed or corrected by
//! another program, unless the book itself is elsewhere. That is only known once everything is
//! read, so until then such a file goes on as the book that it was.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

use bathynomos_save::Digest;

use super::Known;

/// What a look left unread, because it still changes or for lack of time.
#[derive(Debug, Clone, Copy)]
pub(super) struct Left {
    pub any: bool,
    /// Whether a book that is known is among it: its new content may be that of others.
    pub of_known: bool,
}

impl Known {
    /// Whether it is a book, and which one is still to decide.
    pub(super) fn is_to_name(&self) -> bool {
        self.about.is_some() && !self.is_named
    }
}

/// Tells the files that moved before their books were decided which ones were there, from those
/// that are `gone`.
pub(super) fn follow_moved(present: &mut BTreeMap<PathBuf, Known>, gone: &HashMap<PathBuf, Known>) {
    let undecided = gone.values().filter(|known| known.is_to_name());
    let undecided = undecided.filter_map(|known| Some((known.digest, known.book?)));
    let undecided: HashMap<Digest, Digest> = undecided.collect();
    let new = present.values_mut();
    for known in new.filter(|known| known.is_to_name() && known.book.is_none()) {
        known.book = undecided.get(&known.digest).copied();
    }
}

/// The files whose books can be told, with their digests and their books. `books` has those of
/// the digests that were seen before.
pub(super) fn name(
    present: &BTreeMap<PathBuf, Known>,
    books: &HashMap<Digest, Digest>,
    unread: Left,
) -> Vec<(PathBuf, Digest, Digest)> {
    let to_name = || present.iter().filter(|(_, known)| known.is_to_name());
    let is_seen = |known: &Known| books.contains_key(&known.digest);
    // The books whose files are known, which no other content can be.
    let named = present.values().filter(|known| known.is_named);
    let named = named.filter_map(|known| known.book);
    let seen = to_name().filter_map(|(_, known)| books.get(&known.digest).copied());
    let mut taken: HashSet<Digest> = named.chain(seen).collect();

    let mut decided = books.clone();
    let mut replaced = HashSet::new();
    for (_, known) in to_name().filter(|(_, known)| !is_seen(known)) {
        let Some(before) = known.book else {
            continue;
        };
        replaced.insert(known.digest);
        // Copies that changed in the same way are still one.
        if !unread.any && !decided.contains_key(&known.digest) && taken.insert(before) {
            decided.insert(known.digest, before);
        }
    }
    for (_, known) in to_name() {
        let is_sure = !unread.any || !unread.of_known && !replaced.contains(&known.digest);
        if is_sure {
            decided.entry(known.digest).or_insert(known.digest);
        }
    }
    to_name()
        .filter_map(|(path, known)| {
            let book = decided.get(&known.digest)?;
            Some((path.clone(), known.digest, *book))
        })
        .collect()
}

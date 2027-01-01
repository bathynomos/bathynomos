//! What keeps the titles of some media: a drive, a server, or several together.

use crate::space::{Collection, Told};
use crate::title::Id;

/// Its calls block, and may be made from several threads.
pub trait Source: Send + Sync {
    /// All that can be read now: what does not answer is left out.
    fn collection(&self) -> Collection;
    /// What the page of a title tells; `None` when it is not one of its titles, or is gone.
    fn told(&self, id: &Id) -> Option<Told>;
    /// The file of a picture.
    fn cover(&self, id: &Id) -> Option<Vec<u8>>;
}

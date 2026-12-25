//! What a transfer from a network keeps between two runs
//! ([ADR 0051](../../../docs/adr/0051-one-place-to-add-games-and-apps.md)):
//!
//! ```text
//! <root>/transfers/<id>/recipe            the recipe that was asked for
//! <root>/transfers/<id>/<place>/download  a download, by its place in the recipe
//! ```
//!
//! It is where the program goes, the console or a drive, so that a download is linked there.
//! Whatever downloads a file can write in the whole of its directory, so each has its own,
//! and a download counts only once its SHA-256 was checked, when it is installed.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use hearth_recipe::Download;
use tracing::{error, info};

use crate::fetch::FetchFailed;
use crate::import::{self, CopyFailure, Failure};
use crate::interrupt::{Interrupt, Interruption};
use crate::library::{Error, Library, Result, remove_tree, sync_dir};
use crate::places::Root;
use crate::programs::{self, FoundRecipe, NotInstalled};
use crate::scan::Reason;
use crate::transfers::{Transfer, TransferId, TransferRequest};

const RECIPE_FILE: &str = "recipe";
const DOWNLOAD_FILE: &str = "download";

impl Library {
    /// [`Library::add_transfer`], for one that downloads what `found` needs. The recipe is kept
    /// with it: where it comes from may have another in its place by the time the transfer runs.
    pub fn add_download(
        &self,
        request: &TransferRequest,
        replaced: &[TransferId],
        found: &FoundRecipe,
    ) -> Result<Option<Transfer>, NotInstalled> {
        let root = self.root_of(request.place).ok_or(Error::DriveAway)?;
        self.add_transfer_with(request, replaced, |id| {
            self.keep_recipe(id, found, &root)
                .inspect_err(|_| self.delete_downloads(id))
        })
    }

    fn keep_recipe(
        &self,
        id: TransferId,
        found: &FoundRecipe,
        root: &Root,
    ) -> Result<(), NotInstalled> {
        let directory = transfer_dir(root, id);
        // A power cut may have left that of a transfer that was never in the list.
        self.delete_downloads(id);
        fs::create_dir(&directory)?;
        let kept = directory.join(RECIPE_FILE);
        if programs::copy_recipe(&found.path, &kept)? != found.digest {
            return Err(NotInstalled::Failed(Reason::Damaged));
        }
        File::open(kept)?.sync_all()?;
        sync_dir(&directory)?;
        sync_dir(&root.transfers_dir())?;
        Ok(())
    }

    /// The recipe that was kept for `transfer`.
    pub fn kept_recipe(&self, transfer: &Transfer) -> Result<FoundRecipe, NotInstalled> {
        let root = self.root_of(transfer.place).ok_or(Error::DriveAway)?;
        let recipe = FoundRecipe::read(&transfer_dir(&root, transfer.id).join(RECIPE_FILE));
        recipe.map_err(|error| NotInstalled::Failed(error.into()))
    }

    /// Downloads what `found`, the recipe kept for `transfer`, needs, from where an
    /// earlier run stopped, for [`Library::install_program`] to take. `progress` gets the
    /// bytes that are there. Blocks for as long as it takes: call it off the UI thread.
    pub fn download(
        &self,
        transfer: &Transfer,
        found: &mut FoundRecipe,
        interrupt: &Interrupt,
        mut progress: impl FnMut(u64),
    ) -> Result<(), NotInstalled> {
        self.fetch_parts(transfer, found, interrupt, &mut progress)
            .map_err(|failure| failure.or_removal(transfer.place, interrupt))
    }

    fn fetch_parts(
        &self,
        transfer: &Transfer,
        found: &mut FoundRecipe,
        interrupt: &Interrupt,
        progress: &mut dyn FnMut(u64),
    ) -> Result<(), NotInstalled> {
        let root = self.root_of(transfer.place).ok_or(Error::DriveAway)?;
        let recipe = &found.recipe;
        self.check_installable(recipe)?;
        self.check_offer(found)?;
        let Some(fetcher) = &self.fetcher else {
            return Err(NotInstalled::NotDownloaded(FetchFailed::Failed));
        };
        let files: Vec<_> = (0..recipe.downloads.len())
            .map(|place| {
                let directory = transfer_dir(&root, transfer.id).join(place.to_string());
                fs::create_dir_all(&directory)?;
                Ok(directory.join(DOWNLOAD_FILE))
            })
            .collect::<io::Result<_>>()?;
        let mut left = 0u64;
        for (download, file) in recipe.downloads.iter().zip(&files) {
            left = left.saturating_add(download.size.saturating_sub(present(file)?));
        }
        self.make_room_beside_import(&root, left)?;

        let mut before = 0;
        for (download, file) in recipe.downloads.iter().zip(&files) {
            fetcher
                .fetch(
                    &download.url,
                    file,
                    download.size,
                    &mut |present| progress(before + present),
                    &|| interrupt.is_stopped(),
                )
                .map_err(|failed| match failed {
                    FetchFailed::Stopped => NotInstalled::Interrupted(Interruption::Stopped),
                    failed => NotInstalled::NotDownloaded(failed),
                })?;
            before += present(file)?;
            progress(before);
        }
        found.parts.downloads = files.into_iter().map(|file| vec![file]).collect();
        Ok(())
    }

    /// Bytes of `found` that were downloaded under `root` for a transfer.
    pub(crate) fn downloaded(&self, found: &FoundRecipe, root: &Root) -> u64 {
        let downloads = found.recipe.downloads.iter().zip(&found.parts.downloads);
        downloads
            .filter(|(_, files)| files.iter().any(|file| is_downloaded(file, root)))
            .map(|(download, _)| download.size)
            .fold(0, u64::saturating_add)
    }

    /// Deletes what the transfer `id`, which no longer runs, keeps. A drive that is away is
    /// cleared once it is back.
    pub(crate) fn delete_downloads(&self, id: TransferId) {
        for root in self.roots() {
            delete(&transfer_dir(&root, id));
        }
    }

    /// Deletes what is under `root` of transfers that are no longer in the list.
    pub(crate) fn clear_downloads(&self, root: &Root) -> Result<()> {
        // Read first: a transfer added meanwhile is not in the list.
        let entries: Vec<_> = fs::read_dir(root.transfers_dir())?.collect::<io::Result<_>>()?;
        let transfers = self.transfers()?.into_iter();
        let kept: HashSet<_> = transfers.map(|one| transfer_dir(root, one.id)).collect();
        for entry in entries {
            if !kept.contains(&entry.path()) {
                info!(path = %entry.path().display(), "deleting what a transfer left");
                delete(&entry.path());
            }
        }
        Ok(())
    }
}

pub(crate) fn transfer_dir(root: &Root, id: TransferId) -> PathBuf {
    root.transfers_dir().join(id.to_string())
}

/// Whether the file at `path` was downloaded under `root` for a transfer.
pub(crate) fn is_downloaded(path: &Path, root: &Root) -> bool {
    path.starts_with(root.transfers_dir())
}

/// Bytes of the download `file` that are there.
fn present(file: &Path) -> io::Result<u64> {
    match fs::metadata(file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(0),
        metadata => Ok(metadata?.len()),
    }
}

/// What cannot be deleted only takes room, until the next start.
fn delete(directory: &Path) {
    if let Err(error) = remove_tree(directory)
        && error.kind() != io::ErrorKind::NotFound
    {
        error!(path = %directory.display(), %error, "cannot delete what a transfer left");
    }
}

/// Puts the file `from`, which was downloaded, at `to` too, and checks it there. One that is
/// not the right one is deleted: the next run downloads it again.
pub(crate) fn take(
    download: &Download,
    from: &Path,
    to: &Path,
    interrupt: &Interrupt,
) -> Result<(), Failure> {
    let check = || {
        fs::hard_link(from, to).map_err(CopyFailure::Write)?;
        let mut file = File::open(to).map_err(CopyFailure::Write)?;
        let checked = import::copy(
            &mut file,
            &mut io::sink(),
            download.size,
            interrupt,
            &mut |_| {},
        )?;
        if checked.sha256 != download.sha256 {
            return Err(CopyFailure::Damaged);
        }
        Ok(())
    };
    check().map_err(|failure| {
        match failure {
            CopyFailure::Damaged => {
                fs::remove_file(from).map_or_else(CopyFailure::Write, |()| CopyFailure::Damaged)
            }
            // No drive is read.
            CopyFailure::Read(error) => CopyFailure::Write(error),
            failure => failure,
        }
        .at(from)
    })
}

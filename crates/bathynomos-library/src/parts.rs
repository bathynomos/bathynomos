//! What the recipes of a drive need, whatever they install: finding it, copying it, checked,
//! and putting it together
//! ([ADR 0041](../../../docs/adr/0041-recipes.md#installing)).

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::slice;

use bathynomos_game_files::scan::MAX_DEPTH;
use bathynomos_recipe::{Content, Download, EngineRecipe, Layer, Offered, PlayerFile, Recipe};
use tracing::warn;

use crate::downloads::{is_downloaded, take};
use crate::format;
use crate::import::{self, CopyFailure, Failure};
use crate::interrupt::Interrupt;
use crate::library::Library;
use crate::limits::ENTRIES_LIMIT;
use crate::package::{self, Archive};
use crate::places::{Place, Root};
use crate::programs::{InstallProgress, NotInstalled};
use crate::recipe::{self, RecipeFile};
use crate::scan::Reason;
use crate::tree;
use crate::unpack;

/// The files that may be what a recipe needs, on the drives or downloaded.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Parts {
    /// For each download, those of its size, the ones with its name first.
    pub downloads: Vec<Vec<PathBuf>>,
    /// For each file that the player supplies, what the recipe describes, by path.
    pub offered: Vec<Vec<PathBuf>>,
}

impl Parts {
    pub(crate) fn none_of(recipe: &Recipe) -> Self {
        Self {
            downloads: vec![Vec::new(); recipe.downloads.len()],
            offered: vec![Vec::new(); recipe.files.len()],
        }
    }

    /// Bytes of `downloads` that were downloaded under `root` for a transfer.
    pub(crate) fn downloaded(&self, downloads: &[Download], root: &Root) -> u64 {
        downloads
            .iter()
            .zip(&self.downloads)
            .filter(|(_, files)| files.iter().any(|file| is_downloaded(file, root)))
            .map(|(download, _)| download.size)
            .fold(0, u64::saturating_add)
    }

    /// The files that are `downloads`, by their size and their name.
    pub(crate) fn brought<'a>(
        &'a self,
        downloads: &'a [Download],
    ) -> impl Iterator<Item = &'a Path> {
        let downloads = downloads.iter().zip(&self.downloads);
        downloads.flat_map(|(download, found)| {
            let paths = found.iter().map(PathBuf::as_path);
            paths.filter(|path| has_name_of(path, download))
        })
    }

    /// The first of `downloads` that no file can be.
    pub(crate) fn lacking<'a>(&self, downloads: &'a [Download]) -> Option<&'a Download> {
        let mut downloads = downloads.iter().zip(&self.downloads);
        downloads.find_map(|(download, found)| found.is_empty().then_some(download))
    }
}

/// What a recipe looks for on the drives.
#[derive(Clone, Copy)]
pub(crate) struct Needs<'a> {
    pub downloads: &'a [Download],
    pub files: &'a [PlayerFile],
}

impl<'a> From<&'a Recipe> for Needs<'a> {
    fn from(recipe: &'a Recipe) -> Self {
        Self {
            downloads: &recipe.downloads,
            files: &recipe.files,
        }
    }
}

impl<'a> From<&'a EngineRecipe> for Needs<'a> {
    fn from(recipe: &'a EngineRecipe) -> Self {
        Self {
            downloads: &recipe.downloads,
            files: &[],
        }
    }
}

/// Finds on the drives mounted at `mounts` what each of `recipes` looks for. `None` once
/// `interrupt` is set. Blocks on the drives: call it off the UI thread.
pub(crate) fn find_parts(
    recipes: &[Needs<'_>],
    mounts: &[PathBuf],
    interrupt: &Interrupt,
) -> Option<Vec<Parts>> {
    let starts = mounts.iter().map(|mount| (mount.clone(), 0)).collect();
    find_parts_below(recipes, starts, interrupt)
}

/// The same in directories, each with how deep it is below its drive.
pub(crate) fn find_parts_below(
    recipes: &[Needs<'_>],
    mut pending: Vec<(PathBuf, usize)>,
    interrupt: &Interrupt,
) -> Option<Vec<Parts>> {
    let mut parts: Vec<_> = recipes
        .iter()
        .map(|recipe| Parts {
            downloads: vec![Vec::new(); recipe.downloads.len()],
            offered: vec![Vec::new(); recipe.files.len()],
        })
        .collect();
    if recipes.is_empty() {
        return Some(parts);
    }
    let wanted = Wanted::by(recipes);
    while let Some((directory, depth)) = pending.pop() {
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) => {
                warn!(dir = %directory.display(), %error, "cannot read a folder of the drive");
                continue;
            }
        };
        for entry in entries.flatten() {
            if interrupt.get().is_some() {
                return None;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if format::is_system_entry(&name) {
                continue;
            }
            if metadata.is_dir() && depth < MAX_DEPTH {
                pending.push((entry.path(), depth + 1));
            } else if metadata.is_file() {
                for &(recipe, index) in wanted.sizes.get(&metadata.len()).into_iter().flatten() {
                    let found = &mut parts[recipe].downloads[index];
                    if has_name_of(&entry.path(), &recipes[recipe].downloads[index]) {
                        found.insert(0, entry.path());
                        found.truncate(DOWNLOADS_KEPT);
                    } else if found.len() < DOWNLOADS_KEPT {
                        found.push(entry.path());
                    }
                }
                let extension = format::extension_of(&name);
                let by_extension = extension.and_then(|name| wanted.extensions.get(&name));
                let by_name = wanted.names.get(&name.to_lowercase());
                for &(recipe, index) in by_extension.into_iter().chain(by_name).flatten() {
                    let path = match recipes[recipe].files[index].offered {
                        // The drive itself is no folder of a game.
                        Offered::FolderWith(_) if depth == 0 => continue,
                        Offered::FolderWith(_) => directory.clone(),
                        Offered::Names(_) | Offered::Extensions(_) => entry.path(),
                    };
                    let offered = &mut parts[recipe].offered[index];
                    if offered.len() < OFFERED_LIMIT && !offered.contains(&path) {
                        offered.push(path);
                    }
                }
            }
        }
    }
    for parts in &mut parts {
        parts.offered.iter_mut().for_each(|found| found.sort());
    }
    Some(parts)
}

/// Most files of the size of a download that are kept, which its SHA-256 tells apart, and
/// most files that the player is offered for one.
const DOWNLOADS_KEPT: usize = 8;
const OFFERED_LIMIT: usize = 100;

/// What a walk looks for: the parts of recipes, each by the place of its recipe and its own
/// there.
#[derive(Default)]
struct Wanted {
    /// Downloads, by their size.
    sizes: HashMap<u64, Vec<(usize, usize)>>,
    /// Files of the player, by their name in lowercase or by their extension.
    names: HashMap<String, Vec<(usize, usize)>>,
    extensions: HashMap<String, Vec<(usize, usize)>>,
}

impl Wanted {
    fn by(recipes: &[Needs<'_>]) -> Self {
        let mut wanted = Self::default();
        for (place, recipe) in recipes.iter().enumerate() {
            for (index, download) in recipe.downloads.iter().enumerate() {
                let parts = wanted.sizes.entry(download.size).or_default();
                parts.push((place, index));
            }
            for (index, file) in recipe.files.iter().enumerate() {
                let (by, keys) = match &file.offered {
                    Offered::Names(names) => (&mut wanted.names, names.as_slice()),
                    Offered::FolderWith(name) => (&mut wanted.names, slice::from_ref(name)),
                    Offered::Extensions(extensions) => {
                        (&mut wanted.extensions, extensions.as_slice())
                    }
                };
                let keys: HashSet<_> = keys.iter().map(|key| key.to_lowercase()).collect();
                for key in keys {
                    by.entry(key).or_default().push((place, index));
                }
            }
        }
        wanted
    }
}

/// Whether a file on a drive has the name that its address gives a download.
fn has_name_of(path: &Path, download: &Download) -> bool {
    path.file_name().and_then(|name| name.to_str()) == Some(download.file_name())
}

/// The bytes that installing `downloads` writes in all, with the files of their recipe.
pub(crate) fn room(downloads: &[Download]) -> u64 {
    size(downloads)
        .saturating_add(unpack::room(downloads))
        .saturating_add(recipe::FILE_LIMIT + recipe::CONTENT_LIMIT)
}

/// The bytes that are copied of `downloads`.
pub(crate) fn size(downloads: &[Download]) -> u64 {
    let sizes = downloads.iter().map(|download| download.size);
    sizes.fold(0, u64::saturating_add)
}

/// What an installation copies, and how far it is.
pub(crate) struct Copying<'a> {
    pub interrupt: &'a Interrupt,
    pub progress: &'a mut dyn FnMut(InstallProgress),
    pub copied: u64,
    pub total: u64,
}

impl Copying<'_> {
    /// Tells how far it is.
    pub(crate) fn tell(&mut self) {
        (self.progress)(InstallProgress::Copying {
            copied: self.copied,
            total: self.total,
        });
    }

    /// Copies the file `from`, of `size` bytes, to `to`, and returns its SHA-256.
    pub(crate) fn copy(&mut self, from: &Path, to: &Path, size: u64) -> Result<[u8; 32], Failure> {
        let (before, total) = (self.copied, self.total);
        let mut copy = || {
            let mut source = File::open(from).map_err(CopyFailure::Read)?;
            let mut target = File::create_new(to).map_err(CopyFailure::Write)?;
            import::copy(
                &mut source,
                &mut target,
                size,
                self.interrupt,
                &mut |copied| {
                    (self.progress)(InstallProgress::Copying {
                        copied: before + copied,
                        total,
                    });
                },
            )
        };
        let copied = copy().map_err(|failure| failure.at(from))?;
        self.copied += size;
        Ok(copied.sha256)
    }
}

impl Library {
    /// Whether this console has a program that unpacks those of `downloads` that are archives.
    pub(crate) fn unpacks(&self, downloads: &[Download]) -> bool {
        let is_file = |download: &Download| matches!(download.content, Content::File { .. });
        self.unpacker.is_some() || downloads.iter().all(is_file)
    }

    /// Refuses the downloads of an engine that this console cannot unpack.
    pub(crate) fn check_unpacks(&self, downloads: &[Download]) -> Result<(), NotInstalled> {
        if !self.unpacks(downloads) {
            warn!("nothing unpacks what the recipe of an engine brings");
            return Err(NotInstalled::Failed(Reason::NotInstalled));
        }
        Ok(())
    }

    /// Puts `downloads`, which are in `files`, together in the directory of the program.
    pub(crate) fn bring(
        &self,
        downloads: &[Download],
        files: &[PathBuf],
        place: Place,
        program: &Path,
        interrupt: &Interrupt,
    ) -> Result<(), NotInstalled> {
        let mut entries = ENTRIES_LIMIT;
        for (download, file) in downloads.iter().zip(files) {
            self.bring_one(download, file, place, program, &mut entries, interrupt)?;
        }
        Ok(())
    }

    /// Puts a download, the file `file`, in the directory of the program.
    fn bring_one(
        &self,
        download: &Download,
        file: &Path,
        place: Place,
        program: &Path,
        entries: &mut u64,
        interrupt: &Interrupt,
    ) -> Result<(), NotInstalled> {
        let into = tree::create(program, download.into.as_deref().unwrap_or_default())?;
        if let Content::File { name, executable } = &download.content {
            tree::set_file_mode(file, *executable)?;
            let whole = file.with_extension("file");
            fs::create_dir(&whole)?;
            fs::rename(file, whole.join(name))?;
            return Ok(tree::merge(&whole, &into)?);
        }
        let Some(unpacker) = &self.unpacker else {
            return Err(NotInstalled::Failed(Reason::NotInstalled));
        };
        let directory = file.with_extension("unpacked");
        let unpacked = unpack::unpack(
            unpacker.as_ref(),
            file,
            &download.content,
            place,
            &directory,
            entries,
            interrupt,
        )?;
        fs::remove_file(file)?;
        Ok(tree::merge(&unpacked, &into)?)
    }
}

/// Copies the recipe file `from`, whose SHA-256 was `digest`, in `work`, where nothing changes
/// it any more, and opens it.
pub(crate) fn take_recipe(
    from: &Path,
    digest: [u8; 32],
    work: &Path,
) -> Result<RecipeFile, NotInstalled> {
    let own = work.join("recipe");
    if copy_recipe(from, &own)? != digest {
        return Err(NotInstalled::Failed(Reason::Damaged));
    }
    RecipeFile::open(&own).map_err(|error| NotInstalled::Failed(error.into()))
}

/// Copies the recipe file `from` to `to`, and returns its SHA-256.
pub(crate) fn copy_recipe(from: &Path, to: &Path) -> Result<[u8; 32], Failure> {
    let copy = || {
        let mut source = File::open(from).map_err(CopyFailure::Read)?;
        let size = source.metadata().map_err(CopyFailure::Read)?.len();
        if size > recipe::FILE_LIMIT {
            return Err(CopyFailure::Damaged);
        }
        let mut target = File::create_new(to).map_err(CopyFailure::Write)?;
        import::copy(
            &mut source,
            &mut target,
            size,
            &Interrupt::new(),
            &mut |_| {},
        )
    };
    copy()
        .map(|copied| copied.sha256)
        .map_err(|failure| failure.at(from))
}

/// Puts in `work` the files `parts` that are `downloads`: those of a drive are copied, and
/// those downloaded under `root` for a transfer are linked. Returns where each is.
pub(crate) fn fetch(
    downloads: &[Download],
    parts: &Parts,
    root: &Root,
    work: &Path,
    copying: &mut Copying<'_>,
) -> Result<Vec<PathBuf>, NotInstalled> {
    let mut files = Vec::new();
    for (index, (download, found)) in downloads.iter().zip(&parts.downloads).enumerate() {
        let to = work.join(index.to_string());
        match found.as_slice() {
            [from] if is_downloaded(from, root) => {
                take(download, from, &to, copying.interrupt)?;
            }
            from => fetch_one(download, from, &to, copying)?
                .ok_or(NotInstalled::LacksDownload(index))?,
        }
        files.push(to);
    }
    Ok(files)
}

/// Copies to `to` the one of the files `found` that is the download, if one is. Fails when
/// none is and one has its name, or could not be read.
fn fetch_one(
    download: &Download,
    found: &[PathBuf],
    to: &Path,
    copying: &mut Copying<'_>,
) -> Result<Option<()>, Failure> {
    let before = copying.copied;
    let mut reason = None;
    for from in found {
        copying.copied = before;
        match copying.copy(from, to, download.size) {
            Ok(sha256) if sha256 == download.sha256 => return Ok(Some(())),
            Ok(_) if has_name_of(from, download) => reason = Some(Reason::Damaged),
            Ok(_) => {}
            Err(Failure::Skip(why)) => reason = reason.or(Some(why)),
            Err(failure) => return Err(failure),
        }
        warn!(path = %from.display(), "a file is not the download of its size");
        if let Err(error) = fs::remove_file(to)
            && error.kind() != io::ErrorKind::NotFound
        {
            return Err(error.into());
        }
    }
    reason.map_or(Ok(None), |reason| Err(Failure::Skip(reason)))
}

/// Lays the recipe's own files over what was brought. `place` is the directory of each layer.
pub(crate) fn lay_own_files(
    file: &mut RecipeFile,
    place: impl Fn(Layer) -> PathBuf,
    work: &Path,
) -> Result<(), NotInstalled> {
    let unpacked = work.join("own");
    for (index, path) in file.own_files() {
        let is_program = extract(&mut file.archive, index, &unpacked)?;
        tree::set_file_mode(&unpacked, is_program)?;
        tree::put(&unpacked, &place(path.layer), &path.path)?;
    }
    Ok(())
}

/// Writes an entry of a recipe file, which was checked, at `to`. Returns whether it is a
/// program.
pub(crate) fn extract(
    archive: &mut Archive,
    index: usize,
    to: &Path,
) -> Result<bool, NotInstalled> {
    let mut entry = archive
        .by_index(index)
        .map_err(|error| CopyFailure::Package(package::from_zip(error)).at(to))?;
    let mut file = File::create_new(to)?;
    let size = entry.size();
    import::copy(&mut entry, &mut file, size, &Interrupt::new(), &mut |_| {})
        .map_err(|failure| failure.at(to))?;
    Ok(entry.unix_mode().is_some_and(|mode| mode & 0o111 != 0))
}

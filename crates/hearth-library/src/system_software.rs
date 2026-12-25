//! The system software of the consoles that start no game without it, which the player copies
//! from their own console
//! ([ADR 0084](../../../docs/adr/0084-the-system-software-of-the-players-console.md)).
//!
//! ```text
//! <data>/system-software/<system id>/<region>  beside the library
//! ```
//!
//! It is recognised by its structure, on a drive or in a ZIP archive, whatever its name. The
//! region of a game is kept beside the game's files, so that a launch reads no disc.

use std::cmp::Reverse;
use std::fs::{self, File};
use std::io::{self, Read, Write as _};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

use hearth_games::SystemId;
use tracing::{error, info, warn};

use crate::cover::ArtFormat;
use crate::files::{At, Found};
use crate::format::{self, PACKAGE_EXTENSION, ZIP_EXTENSION};
use crate::import::{self, CopyFailure, Failure, ImportEnd, ImportReport};
use crate::interrupt::{Interrupt, REMOVAL_REPORTED_WITHIN};
use crate::kept::remove_dir;
use crate::library::{Game, Library, Result, lock, sync_dir};
use crate::package::{self, Archive, PackageError};
use crate::region::Region;
use crate::scan::{FileName, NotImported, Reason};

/// The consoles whose system software is recognised.
const SYSTEMS: [SystemId; 1] = [SystemId::Ps2];

/// The sizes of the memory of a PlayStation 2 that holds it, in bytes.
const SIZES: RangeInclusive<u64> = 4 << 20..=8 << 20;

/// How much of its start holds what tells it, in bytes.
const START: u64 = 512 << 10;

/// Most entries of one archive that are read for it. Each may have to be unpacked as far as
/// [`START`].
const ARCHIVE_READ_LIMIT: usize = 1_000;

/// The file of a game's directory that has its region.
const REGION_FILE: &str = "region";

/// Extensions of pictures, sounds and films, which are not opened.
const MEDIA: &[&str] = &[
    "aac", "avi", "bmp", "flac", "gif", "jpeg", "jpg", "m4a", "m4v", "mkv", "mov", "mp3", "mp4",
    "mpeg", "mpg", "ogg", "opus", "png", "tif", "tiff", "wav", "webm", "webp", "wma", "wmv",
];

/// The system software of a console found on a drive, for one region or several.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SystemSoftware {
    system: SystemId,
    /// One for each region.
    copies: Vec<SoftwareFile>,
}

impl SystemSoftware {
    pub fn system(&self) -> SystemId {
        self.system
    }

    /// What its import copies, in bytes, or what is on the console already.
    pub fn size(&self) -> u64 {
        let all = self.already_on_console();
        self.copies
            .iter()
            .filter(|copy| all || !copy.already_on_console)
            .map(|copy| copy.found.size)
            .sum()
    }

    /// The console has the same files.
    pub fn already_on_console(&self) -> bool {
        self.copies.iter().all(|copy| copy.already_on_console)
    }
}

/// A file that holds system software.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct SoftwareFile {
    /// The file, or the archive that has it.
    path: PathBuf,
    /// Its name in the archive.
    entry: Option<String>,
    found: Found,
    software: Software,
    already_on_console: bool,
}

impl SoftwareFile {
    fn file_name(&self) -> FileName {
        FileName {
            file: self
                .path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            entry: self
                .entry
                .as_deref()
                .map(|name| format::base_name(name).to_owned()),
        }
    }
}

/// What system software says of itself.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Software {
    system: SystemId,
    region: Region,
    /// Its version and its date, whose order is that of their text.
    version: String,
}

/// The system software of a console that Hearth has.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct InstalledSoftware {
    pub system: SystemId,
    /// Of every region, in bytes.
    pub size: u64,
}

/// Whether games of `systems` may need system software that is recognised.
pub(crate) fn is_looked_for(systems: &[SystemId]) -> bool {
    SYSTEMS.iter().any(|system| systems.contains(system))
}

/// Whether a file of this name may hold it.
fn may_be_named(name: &str) -> bool {
    format::file_type(name).is_none()
        && ArtFormat::of_name(name).is_none()
        && format::extension_of(name).is_none_or(|extension| {
            !MEDIA.contains(&extension.as_str())
                && ![PACKAGE_EXTENSION, ZIP_EXTENSION].contains(&extension.as_str())
        })
}

/// The system software in the file `name` at `path`, if that is what it holds.
pub(crate) fn in_file(name: &str, path: &Path) -> Result<Option<SoftwareFile>, PackageError> {
    if !may_be_named(name) {
        return Ok(None);
    }
    let found = Found::on_drive(
        path.to_owned(),
        &fs::metadata(path).map_err(package::from_io)?,
    );
    copy_of(path, None, found, None)
}

/// The system software that the archive at `path` holds, and whether the drive gave all that
/// was read of it.
pub(crate) fn in_archive(
    path: &Path,
    archive: &mut Archive,
    interrupt: &Interrupt,
) -> (Vec<SoftwareFile>, bool) {
    let mut copies = Vec::new();
    let mut read = true;
    let entries: Vec<_> = (0..archive.len())
        .filter_map(|index| Some((index, archive.name_for_index(index)?.ok()?.into_owned())))
        .filter(|(_, name)| {
            !name.split(['/', '\\']).any(format::is_system_entry) && may_be_named(name)
        })
        .collect();
    let mut examined = 0;
    for (index, name) in entries {
        if interrupt.get().is_some() || examined == ARCHIVE_READ_LIMIT {
            break;
        }
        // An entry that cannot be read is no game either, and is passed over as one.
        let copy = package::found(archive, index).and_then(|found| {
            examined += usize::from(SIZES.contains(&found.size));
            copy_of(path, Some(name), found, Some(archive))
        });
        match copy {
            Ok(copy) => copies.extend(copy),
            Err(error) => read &= error != PackageError::Unreadable,
        }
    }
    (copies, read)
}

fn copy_of(
    path: &Path,
    entry: Option<String>,
    found: Found,
    archive: Option<&mut Archive>,
) -> Result<Option<SoftwareFile>, PackageError> {
    if !SIZES.contains(&found.size) {
        return Ok(None);
    }
    let start = found.at.read(path, archive, START)?;
    Ok(identify_playstation_2(&start).map(|software| SoftwareFile {
        path: path.to_owned(),
        entry,
        found,
        software,
        already_on_console: false,
    }))
}

/// What the system software of a PlayStation 2 that begins with `start` says of itself. It is
/// a run of files, each aligned to 16 bytes; the second is the table of all, whose entries have
/// a name, the size of what is said elsewhere of the file, and its own size.
fn identify_playstation_2(start: &[u8]) -> Option<Software> {
    const ALIGNMENT: usize = 16;
    let (blocks, _) = start.as_chunks::<ALIGNMENT>();
    let entry = |block: &[u8; ALIGNMENT]| {
        let name = block[..10].split(|&byte| byte == 0).next()?;
        let size = u32::from_le_bytes([block[12], block[13], block[14], block[15]]);
        let size = usize::try_from(size).ok()?;
        (!name.is_empty()).then(|| (name.to_vec(), size))
    };
    let blocks_of = |size: usize| size.div_ceil(ALIGNMENT);
    let table = blocks.windows(2).enumerate().position(|(at, first)| {
        entry(&first[0]).is_some_and(|(name, size)| name == b"RESET" && blocks_of(size) == at)
            && entry(&first[1]).is_some_and(|(name, _)| name == b"ROMDIR")
    })?;
    let mut at = 0;
    for (name, size) in blocks[table..].iter().map_while(entry) {
        if name == b"ROMVER" {
            return version(start.get(at * ALIGNMENT..)?.get(..size)?);
        }
        at += blocks_of(size);
    }
    None
}

/// Reads "VVVVRTYYYYMMDD": the version, the region, the type of the console, and the date.
fn version(text: &[u8]) -> Option<Software> {
    let (version, rest) = text.split_first_chunk::<4>()?;
    let (&[region, kind], rest) = rest.split_first_chunk::<2>()?;
    let (date, _) = rest.split_first_chunk::<8>()?;
    let is_number = |text: &[u8]| text.iter().all(u8::is_ascii_digit);
    if !is_number(version) || !is_number(date) || !kind.is_ascii_uppercase() {
        return None;
    }
    Some(Software {
        system: SystemId::Ps2,
        region: Region::of_letter(region)?,
        version: [&version[..], date]
            .concat()
            .into_iter()
            .map(char::from)
            .collect(),
    })
}

impl Library {
    /// The software among `copies` that the player can import: for each region of a console the
    /// newest, or of several the one that is there already.
    pub(crate) fn offered_software(&self, mut copies: Vec<SoftwareFile>) -> Vec<SystemSoftware> {
        for copy in &mut copies {
            copy.already_on_console = self.has_software(copy);
        }
        copies.sort_by_cached_key(|copy| {
            let software = &copy.software;
            (
                software.system.as_str(),
                software.region,
                Reverse((software.version.clone(), copy.already_on_console)),
                copy.path.clone(),
            )
        });
        copies.dedup_by_key(|copy| (copy.software.system, copy.software.region));
        copies
            .chunk_by(|a, b| a.software.system == b.software.system)
            .map(|copies| SystemSoftware {
                system: copies[0].software.system,
                copies: copies.to_vec(),
            })
            .collect()
    }

    /// Whether the console has the same file. One that cannot be read is another.
    fn has_software(&self, copy: &SoftwareFile) -> bool {
        let there = self.software_path(&copy.software);
        fs::metadata(&there).is_ok_and(|there| there.len() == copy.found.size)
            && copy
                .found
                .at
                .read(&copy.path, None, copy.found.size)
                .is_ok_and(|bytes| fs::read(&there).is_ok_and(|there| there == bytes))
    }

    /// Copies `software`, found by [`Library::scan`], to the console, in place of any of the
    /// same region, until done or until `interrupt` is set. `progress` gets the bytes copied so
    /// far. Another import waits for this one to end.
    pub fn import_system_software(
        &self,
        software: &SystemSoftware,
        interrupt: &Interrupt,
        mut progress: impl FnMut(u64),
    ) -> ImportReport {
        let _import = lock(&self.import_lock);
        let mut report = ImportReport::of(ImportEnd::Completed);
        if software.already_on_console() {
            report.system_software_there = 1;
            return report;
        }
        let mut copied = 0;
        for copy in &software.copies {
            if copy.already_on_console {
                continue;
            }
            let failure = match self.import_copy(copy, interrupt, &mut |bytes| {
                progress(copied + bytes);
            }) {
                Ok(()) => {
                    info!(system = %software.system, region = %copy.software.region,
                        "system software imported");
                    report.system_software = 1;
                    copied += copy.found.size;
                    continue;
                }
                Err(failure) => failure,
            };
            let reason = match failure {
                Failure::Skip(reason) => {
                    // The drive may have gone, which a read error does not tell.
                    if reason == Reason::Unreadable
                        && let Some(interruption) = interrupt.wait(REMOVAL_REPORTED_WITHIN)
                    {
                        report.end = ImportEnd::Interrupted(interruption);
                        return report;
                    }
                    Some(reason)
                }
                Failure::End(end, reason) => {
                    report.end = end;
                    reason
                }
                Failure::Library(error) => {
                    error!(%error, "cannot keep system software");
                    Some(Reason::NotCopied)
                }
            };
            report.not_imported.extend(reason.map(|reason| NotImported {
                file: copy.file_name(),
                reason,
            }));
            if report.end != ImportEnd::Completed {
                return report;
            }
            copied += copy.found.size;
        }
        report
    }

    fn import_copy(
        &self,
        copy: &SoftwareFile,
        interrupt: &Interrupt,
        progress: &mut dyn FnMut(u64),
    ) -> Result<(), Failure> {
        let console = self.console();
        let size = copy.found.size;
        self.make_room(&console, size)?;
        let staged = console.incoming_dir().join("system-software");
        let mut destination = File::create(&staged)?;
        let copied = copy
            .open(|source| import::copy(source, &mut destination, size, interrupt, progress))
            .and_then(|_| destination.sync_all().map_err(CopyFailure::Write));
        if let Err(failure) = copied {
            fs::remove_file(&staged)?;
            return Err(failure.at(&copy.path));
        }
        let place = self.software_path(&copy.software);
        let dir = self.software_dir(copy.software.system);
        let _commit = lock(&self.commit_lock);
        fs::create_dir_all(&dir)?;
        fs::rename(staged, place)?;
        for dir in [&dir, self.system_software_dir()] {
            sync_dir(dir)?;
        }
        Ok(())
    }

    /// The system software on the console, one for each of its consoles.
    pub fn system_software(&self) -> Result<Vec<InstalledSoftware>> {
        let mut installed = Vec::new();
        for system in SYSTEMS {
            let mut size = 0;
            for region in self.regions(system)? {
                size += fs::metadata(self.software_dir(system).join(region.to_string()))?.len();
            }
            if size > 0 {
                installed.push(InstalledSoftware { system, size });
            }
        }
        Ok(installed)
    }

    /// Removes the system software of `system`, of every region. A game that runs has its own
    /// copy.
    pub fn remove_system_software(&self, system: SystemId) -> Result<()> {
        let _commit = lock(&self.commit_lock);
        let removed = self.console().incoming_dir().join("removed-software");
        remove_dir(&removed)?;
        match fs::rename(self.software_dir(system), &removed) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            moved => moved?,
        }
        sync_dir(self.system_software_dir())?;
        if let Err(error) = remove_dir(&removed) {
            warn!(%error, "what is left of system software stays until the next start");
        }
        Ok(())
    }

    /// The system software that starts `game`: that of its region, or else any other. None when
    /// the console has none for its system.
    pub fn system_software_of(&self, game: &Game) -> Result<Option<PathBuf>> {
        let regions = self.regions(game.system)?;
        let own = self.region_of(game).filter(|own| regions.contains(own));
        Ok(own
            .or(regions.first().copied())
            .map(|region| self.software_dir(game.system).join(region.to_string())))
    }

    /// The region of a game, if its disc gave one.
    fn region_of(&self, game: &Game) -> Option<Region> {
        let dir = self.root_of(game.place)?.game_dir(&game.id);
        fs::read_to_string(dir.join(REGION_FILE)).ok()?.parse().ok()
    }

    /// The regions of the software kept for `system`, in order.
    fn regions(&self, system: SystemId) -> Result<Vec<Region>> {
        let entries = match fs::read_dir(self.software_dir(system)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            entries => entries?,
        };
        let mut regions = Vec::new();
        for entry in entries {
            regions.extend(
                entry?
                    .file_name()
                    .to_str()
                    .and_then(|name| name.parse::<Region>().ok()),
            );
        }
        regions.sort_unstable();
        Ok(regions)
    }

    fn software_dir(&self, system: SystemId) -> PathBuf {
        self.system_software_dir().join(system.as_str())
    }

    fn software_path(&self, software: &Software) -> PathBuf {
        self.software_dir(software.system)
            .join(software.region.to_string())
    }
}

impl SoftwareFile {
    fn open<T>(
        &self,
        read: impl FnOnce(&mut dyn Read) -> Result<T, CopyFailure>,
    ) -> Result<T, CopyFailure> {
        match self.found.at {
            At::Entry(index) => {
                let mut archive = package::open(&self.path)?;
                read(&mut archive.by_index(index).map_err(package::from_zip)?)
            }
            At::File(_) | At::Written(_) => {
                read(&mut File::open(&self.path).map_err(CopyFailure::Read)?)
            }
        }
    }
}

/// Writes the region of the game staged in `dir`, whose system software follows it.
pub(crate) fn write_region(dir: &Path, region: Region) -> io::Result<()> {
    let mut file = File::create(dir.join(REGION_FILE))?;
    file.write_all(region.to_string().as_bytes())?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The start of system software whose table comes after `reset` bytes.
    fn software(reset: usize, names: [&str; 2], version: &[u8]) -> Vec<u8> {
        let mut table = Vec::new();
        for (name, size) in [
            (names[0], reset),
            (names[1], 5 * 16),
            ("EXTINFO", 3),
            ("ROMVER", version.len()),
        ] {
            let mut entry = name.as_bytes().to_vec();
            entry.resize(12, 0);
            entry.extend((size as u32).to_le_bytes());
            table.extend(entry);
        }
        table.resize(5 * 16, 0);
        let mut start = vec![0; reset.next_multiple_of(16)];
        start.extend(table);
        start.extend([1; 16]);
        start.extend(version);
        start
    }

    #[test]
    fn it_is_known_by_its_table_and_its_version() {
        let names = ["RESET", "ROMDIR"];
        let known = |start: &[u8]| {
            identify_playstation_2(start).map(|it| (it.region.to_string(), it.version))
        };
        for reset in [0x2700, 0x2701] {
            assert_eq!(
                known(&software(reset, names, b"0160EC20020319\n")),
                Some(("E".into(), "016020020319".into()))
            );
        }
        for other in [
            software(0x2700, ["RESET", "OTHER"], b"0160EC20020319\n"),
            software(0x2700, ["RESE", "ROMDIR"], b"0160EC20020319\n"),
            software(0x2700, names, b"0160eC20020319\n"),
            software(0x2700, names, b"01x0EC20020319\n"),
            software(0x2700, names, b"0160EC2002031"),
            // A table that is not where it says.
            [vec![0; 16], software(0x2700, names, b"0160EC20020319\n")].concat(),
            software(0x2700, names, b"0160EC20020319\n")[..0x2700 + 6 * 16].to_vec(),
            Vec::new(),
        ] {
            assert_eq!(known(&other), None);
        }
    }

    #[test]
    fn a_file_of_another_kind_is_not_opened() {
        for name in ["a.bin", "a.rom0", "a", "SCPH.BIN", ".a"] {
            assert!(may_be_named(name), "{name}");
        }
        for name in [
            "a.ISO", "a.zip", "a.hearth", "a.png", "a.Mp3", "a.mkv", "a.sfc",
        ] {
            assert!(!may_be_named(name), "{name}");
        }
    }
}

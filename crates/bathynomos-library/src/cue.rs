//! Disc images described by a `.cue` sheet: a text file naming the files that hold the
//! tracks of the disc, relative to itself.

use crate::disc::{HEADED_SECTOR, RAW_SECTOR, SECTOR};
use crate::files::{self, Folder, Found, GameFile};
use crate::format;
use crate::package::PackageError;

/// Largest sheet read, in bytes.
pub(crate) const SHEET_LIMIT: u64 = 64 * 1024;

/// Most tracks a disc has, and so most files a sheet names.
pub(crate) const TRACK_LIMIT: usize = 99;

/// The sheet at `path` in `folder` and the files it names, in its order.
pub(crate) fn files(path: &str, folder: &mut dyn Folder) -> Result<Vec<GameFile>, PackageError> {
    with_tracks(path, folder, tracks)
}

/// The sheet at `path` in `folder` and the files that `tracks` finds in its text.
pub(crate) fn with_tracks(
    path: &str,
    folder: &mut dyn Folder,
    tracks: fn(&str) -> Vec<&str>,
) -> Result<Vec<GameFile>, PackageError> {
    let sheet = files::locate(folder, path)?;
    if sheet.size > SHEET_LIMIT {
        return Err(PackageError::NotRecognised);
    }
    let text = folder.read_at(&sheet, 0, SHEET_LIMIT)?;
    let text = String::from_utf8_lossy(&text);
    let tracks = tracks(&text);
    if tracks.is_empty() {
        return Err(PackageError::Damaged);
    }
    if tracks.len() > TRACK_LIMIT {
        return Err(PackageError::NotRecognised);
    }
    let mut files = vec![GameFile {
        path: path.to_owned(),
        found: sheet,
        data: false,
    }];
    for track in tracks {
        let path = beside(path, track);
        files.push(GameFile {
            found: files::locate(folder, &path)?,
            path,
            data: true,
        });
    }
    Ok(files)
}

/// The path of the file that the sheet at `path` names `track`.
pub(crate) fn beside(path: &str, track: &str) -> String {
    let folder = &path[..path.len() - format::base_name(path).len()];
    format!("{folder}{track}")
}

/// The files that a sheet names, each once, up to the first over [`TRACK_LIMIT`].
fn tracks(sheet: &str) -> Vec<&str> {
    let mut tracks = Vec::new();
    for name in commands(sheet).filter_map(|(command, rest)| file(command, rest)) {
        if !tracks.contains(&name) {
            tracks.push(name);
            if tracks.len() > TRACK_LIMIT {
                break;
            }
        }
    }
    tracks
}

/// A track that holds data.
#[derive(PartialEq, Eq, Debug)]
pub(crate) struct DataTrack {
    /// Its file, as the sheet names it.
    pub file: String,
    /// The bytes a sector takes there.
    pub sector_size: usize,
    /// Its first sector in the file.
    pub first_sector: u64,
}

/// Where the game of the disc of `sheet` can be: its first track of data, and for a GD-ROM the
/// first of its area of high density too. One stored in a way that BathynomOS does not know is
/// left out. Two at most, since each may have to be unpacked from an archive.
pub(crate) fn data_tracks(
    sheet: &Found,
    folder: &mut dyn Folder,
) -> Result<Vec<DataTrack>, PackageError> {
    let text = folder.read_at(sheet, 0, SHEET_LIMIT)?;
    Ok(tracks_of_data(&String::from_utf8_lossy(&text)))
}

fn tracks_of_data(sheet: &str) -> Vec<DataTrack> {
    let mut found = Vec::new();
    let mut current = None;
    let mut size = None;
    let mut is_awaited = true;
    let mut is_high_density = false;
    for (command, rest) in commands(sheet) {
        if let Some(name) = file(command, rest) {
            current = Some(name);
            size = None;
        } else if command.eq_ignore_ascii_case("TRACK") {
            size = rest.split_whitespace().nth(1).and_then(size_of_data);
        } else if !is_high_density && starts_high_density(command, rest) {
            is_high_density = true;
            is_awaited = true;
        } else if is_awaited
            && let Some(first_sector) = start(command, rest)
            && let (Some(file), Some(sector_size)) = (current, size)
        {
            found.push(DataTrack {
                file: file.to_owned(),
                sector_size,
                first_sector,
            });
            is_awaited = false;
        }
    }
    found
}

/// Whether the tracks that follow are those of the area of high density of a GD-ROM.
fn starts_high_density(command: &str, rest: &str) -> bool {
    command.eq_ignore_ascii_case("REM") && rest.trim().eq_ignore_ascii_case("HIGH-DENSITY AREA")
}

/// The size of the sectors of a track of data of the type `kind`.
fn size_of_data(kind: &str) -> Option<usize> {
    let (mode, size) = kind.split_once('/')?;
    let size = size.parse().ok()?;
    let known = mode.to_ascii_uppercase().starts_with("MODE")
        && [SECTOR, HEADED_SECTOR, RAW_SECTOR].contains(&size);
    known.then_some(size)
}

/// The sector that an `INDEX` command gives for the start of its track.
fn start(command: &str, rest: &str) -> Option<u64> {
    let (number, time) = rest.trim().split_once(char::is_whitespace)?;
    let is_start = command.eq_ignore_ascii_case("INDEX") && number.parse() == Ok(1);
    is_start.then(|| sectors(time.trim())).flatten()
}

/// A time of a sheet, in minutes, seconds and sectors, of which a second has 75.
fn sectors(time: &str) -> Option<u64> {
    let mut parts = time.splitn(3, ':').map(|part| part.parse::<u32>().ok());
    let mut next = || parts.next().flatten().map(u64::from);
    let (minutes, seconds, sectors) = (next()?, next()?, next()?);
    Some((minutes * 60 + seconds) * 75 + sectors)
}

/// The commands of a sheet, each with the rest of its line.
fn commands(sheet: &str) -> impl Iterator<Item = (&str, &str)> {
    sheet
        .trim_start_matches('\u{feff}')
        .lines()
        .filter_map(|line| line.trim().split_once(char::is_whitespace))
}

/// The name that a `FILE` command gives, in quotes, or ending at the first space.
fn file<'a>(command: &str, rest: &'a str) -> Option<&'a str> {
    if !command.eq_ignore_ascii_case("FILE") {
        return None;
    }
    let rest = rest.trim_start();
    match rest.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next(),
        None => rest.split_whitespace().next(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_names_its_tracks() {
        let sheet = "\u{feff}REM GENRE Racing\r\n\
                     FILE \"Game (Track 1).bin\" BINARY\r\n  TRACK 01 MODE2/2352\r\n    INDEX 01 00:00:00\r\n\
                     file Track2.bin BINARY\r\n  TRACK 02 AUDIO\r\n\
                     FILE \"Game (Track 1).bin\" BINARY\r\n  TITLE \"FILE x\"\r\n";
        assert_eq!(tracks(sheet), ["Game (Track 1).bin", "Track2.bin"]);
        assert!(tracks("FILE").is_empty());
        assert_eq!(tracks("FILE \"unclosed.bin"), ["unclosed.bin"]);
        let long: String = (0..200).map(|n| format!("FILE {n}.bin BINARY\n")).collect();
        assert_eq!(tracks(&long).len(), TRACK_LIMIT + 1);
    }

    #[test]
    fn a_track_of_data_is_where_its_index_says() {
        let tracks = |rest: &str| tracks_of_data(&format!("FILE \"a b.bin\" BINARY\n{rest}"));
        let track = |file: &str, sector_size, first_sector| DataTrack {
            file: file.into(),
            sector_size,
            first_sector,
        };
        assert_eq!(
            tracks(" TRACK 01 MODE2/2352\n  INDEX 01 00:00:00"),
            [track("a b.bin", 2352, 0)]
        );
        assert_eq!(
            tracks(" track 01 mode1/2048\n  INDEX 00 00:00:00\n  INDEX 01 01:02:03"),
            [track("a b.bin", 2048, 4653)]
        );
        assert_eq!(
            tracks(
                " TRACK 01 MODE1/2352\n  INDEX 01 00:00:00\n TRACK 02 AUDIO\n  INDEX 01 00:02:00\n\
                 REM HIGH-DENSITY AREA\nFILE c.bin BINARY\n TRACK 03 MODE1/2352\n  INDEX 01 00:00:00"
            ),
            [track("a b.bin", 2352, 0), track("c.bin", 2352, 0)]
        );
        // The game of a CD made for the Dreamcast comes after its music.
        assert_eq!(
            tracks(
                " TRACK 01 AUDIO\n  INDEX 01 00:00:00\nFILE c.bin BINARY\n\
                 TRACK 02 MODE2/2352\n  INDEX 01 00:00:00"
            ),
            [track("c.bin", 2352, 0)]
        );
        let many = "REM HIGH-DENSITY AREA\nFILE c.bin BINARY\nTRACK 01 MODE1/2352\n\
                    INDEX 01 00:00:00\nTRACK 02 MODE1/2352\nINDEX 01 00:00:00\n";
        assert_eq!(tracks(&many.repeat(50)).len(), 1);
        let first = " TRACK 01 MODE1/2352\n INDEX 01 00:00:00\n";
        assert_eq!(tracks(&format!("{first}{}", many.repeat(50))).len(), 2);
        for rest in [
            "",
            " TRACK 01 AUDIO\n  INDEX 01 00:00:00",
            " TRACK 01 MODE1/0\n  INDEX 01 00:00:00",
            " TRACK 01 MODE1/2352",
            " TRACK 01 MODE1/2352\n  INDEX 01 00:00",
            " TRACK 01 MODE1/2352\nFILE c.bin BINARY\n  INDEX 01 00:00:00",
        ] {
            assert_eq!(tracks(rest), [], "{rest}");
        }
    }
}

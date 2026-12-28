//! Discs of the Dreamcast described by a `.gdi` sheet: a text file that starts with the number
//! of the tracks, and has a line for each one: its number, its first sector on the disc, whether
//! it holds data (4) or music (0), the size of its sectors, its file, relative to the sheet, and
//! where it starts there.

use crate::cue::{self, DataTrack, SHEET_LIMIT, TRACK_LIMIT};
use crate::disc::{RAW_SECTOR, SECTOR};
use crate::files::{Folder, Found, GameFile};
use crate::package::PackageError;

/// The first sector of the area of high density, which holds the game.
const HIGH_DENSITY: u64 = 45_000;

/// The sheet at `path` in `folder` and the files it names, in its order.
pub(crate) fn files(path: &str, folder: &mut dyn Folder) -> Result<Vec<GameFile>, PackageError> {
    cue::with_tracks(path, folder, |text| {
        let mut files = Vec::new();
        for track in tracks(text) {
            if !files.contains(&track.file) {
                files.push(track.file);
            }
        }
        files
    })
}

/// The first track of the area of high density of the disc of `sheet`, when it holds data.
pub(crate) fn data_track(
    sheet: &Found,
    folder: &mut dyn Folder,
) -> Result<Option<DataTrack>, PackageError> {
    let text = folder.read_at(sheet, 0, SHEET_LIMIT)?;
    Ok(high_density(&String::from_utf8_lossy(&text)))
}

fn high_density(sheet: &str) -> Option<DataTrack> {
    let track = tracks(sheet)
        .into_iter()
        .find(|track| track.first_sector == HIGH_DENSITY && track.is_data)?;
    let sector_size = [SECTOR, RAW_SECTOR]
        .into_iter()
        .find(|size| *size == track.sector_size)?;
    Some(DataTrack {
        file: track.file.to_owned(),
        sector_size,
        first_sector: track.start / sector_size as u64,
    })
}

#[derive(PartialEq, Eq, Debug)]
struct Track<'a> {
    first_sector: u64,
    is_data: bool,
    sector_size: usize,
    file: &'a str,
    start: u64,
}

/// Fewest tracks of a GD-ROM: one of data and one of music at low density, then the game.
const FEWEST_TRACKS: usize = 3;

/// The tracks of a sheet, up to the first over [`TRACK_LIMIT`], or none when it lacks one of
/// those it counts, or counts too few.
fn tracks(sheet: &str) -> Vec<Track<'_>> {
    let mut lines = sheet.lines().filter(|line| !line.trim().is_empty());
    let count = lines
        .next()
        .and_then(|line| line.trim().parse().ok())
        .map_or(0, |count: usize| count.min(TRACK_LIMIT + 1));
    let tracks: Vec<_> = lines.map_while(track).take(count).collect();
    if tracks.len() == count && count >= FEWEST_TRACKS {
        tracks
    } else {
        Vec::new()
    }
}

fn track(line: &str) -> Option<Track<'_>> {
    let mut rest = line;
    let mut word = || {
        let (word, after) = rest.trim_start().split_once(char::is_whitespace)?;
        rest = after;
        Some(word)
    };
    let [_, first_sector, kind, sector_size] = [word()?, word()?, word()?, word()?];
    let rest = rest.trim();
    let (file, rest) = match rest.strip_prefix('"') {
        Some(quoted) => quoted.split_once('"')?,
        None => rest.split_once(char::is_whitespace).unwrap_or((rest, "")),
    };
    let start = rest.split_whitespace().next().unwrap_or("0");
    Some(Track {
        first_sector: first_sector.parse().ok()?,
        is_data: kind == "4",
        sector_size: sector_size.parse().ok()?,
        file,
        start: start.parse().ok()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_gives_its_tracks() {
        let sheet = "3\r\n1 0 4 2352 track01.bin 0\r\n\
                     2  756 0 2352 \"a track.raw\" 0\r\n\
                     3 45000 4 2048 track03.iso 4096\r\n\r\n";
        let files: Vec<_> = tracks(sheet).iter().map(|track| track.file).collect();
        assert_eq!(files, ["track01.bin", "a track.raw", "track03.iso"]);
        assert_eq!(
            high_density(sheet),
            Some(DataTrack {
                file: "track03.iso".into(),
                sector_size: 2048,
                first_sector: 2,
            })
        );
    }

    #[test]
    fn a_track_starts_with_its_file_unless_the_sheet_says_where() {
        let start = |rest: &str| {
            let sheet = format!("3\n1 0 4 2352 1.bin 0\n2 9 0 2352 2.raw 0\n3 45000 4 2048 {rest}");
            high_density(&sheet).map(|track| track.first_sector)
        };
        assert_eq!(start("3.iso"), Some(0));
        assert_eq!(start("\"3.iso\""), Some(0));
        assert_eq!(start("3.iso 2048 ; the game"), Some(1));
        assert_eq!(start("3.iso ; the game"), None);
        assert_eq!(start("\"3.iso 0"), None);
    }

    #[test]
    fn a_disc_without_a_game_in_its_area_of_high_density_has_no_track() {
        const LOW: &str = "1 0 4 2352 1.bin 0\n2 9 0 2352 2.raw 0\n";
        for sheet in [
            "".to_owned(),
            format!("3\n{LOW}3 9000 4 2352 3.bin 0"),
            format!("3\n{LOW}3 45000 0 2352 3.raw 0"),
            format!("3\n{LOW}3 45000 4 0 3.bin 0"),
            format!("4\n{LOW}3 45000 4 2352 3.bin 0"),
            format!("{LOW}3 45000 4 2352 3.bin 0"),
            "1\n3 45000 4 2352 3.bin 0".to_owned(),
        ] {
            assert_eq!(high_density(&sheet), None, "{sheet:?}");
        }
    }
}

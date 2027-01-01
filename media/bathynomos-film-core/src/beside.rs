//! The subtitles that are in files of their own, beside that of a film: `Film.fr.forced.srt`.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::Path;

use crate::language::Language;
use crate::tracks::{Purpose, SubtitlesFile, told_by};

/// The formats that are one file each.
const FORMATS: [&str; 4] = ["srt", "ass", "ssa", "vtt"];
/// More than any film has.
const MOST: usize = 30;

/// Those of a film on a drive, in the order of their names.
pub fn subtitles(film: &Path) -> io::Result<Vec<SubtitlesFile>> {
    let (Some(directory), Some(stem)) = (film.parent(), film.file_stem()) else {
        return Ok(Vec::new());
    };
    let Some(stem) = stem.to_str() else {
        return Ok(Vec::new());
    };
    let mut found = Vec::new();
    for entry in fs::read_dir(directory)? {
        let path = entry?.path();
        let is_known = |format: &OsStr| FORMATS.iter().any(|it| format.eq_ignore_ascii_case(it));
        if !path.extension().is_some_and(is_known) {
            continue;
        }
        let words = path.file_stem().and_then(OsStr::to_str);
        let words = words.and_then(|name| name.strip_prefix(stem));
        // Without a point, it is that of another film, such as the second.
        if let Some(words) = words.filter(|words| words.is_empty() || words.starts_with('.'))
            && let Some(location) = path.to_str()
        {
            found.push(told(location, words));
        }
    }
    found.sort_by(|one, other| one.location.cmp(&other.location));
    found.truncate(MOST);
    Ok(found)
}

/// What the words between the name of the film and the format tell.
fn told(location: &str, words: &str) -> SubtitlesFile {
    let mut file = SubtitlesFile {
        location: location.to_owned(),
        language: None,
        title: String::new(),
        purpose: Purpose::Everyone,
        is_forced: false,
    };
    for word in words.split('.').filter(|word| !word.is_empty()) {
        let (purpose, is_forced) = told_by(word);
        let is_impaired = word.eq_ignore_ascii_case("cc");
        if is_forced {
            file.is_forced = true;
        } else if purpose != Purpose::Everyone {
            file.purpose = purpose;
        } else if is_impaired {
            file.purpose = Purpose::Impaired;
        } else if file.language.is_none()
            && let Some(language) = Language::read(&word.replace('_', "-"))
        {
            file.language = Some(language);
        } else if !word.eq_ignore_ascii_case("default") {
            word.clone_into(&mut file.title);
        }
    }
    file
}

#[cfg(test)]
mod tests {
    use std::fs::File;

    use super::*;

    #[test]
    fn the_names_of_the_files_tell_what_they_are() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        for name in [
            "Tide.mkv",
            "Tide.srt",
            "Tide.en.sdh.SRT",
            "Tide.fr.forced.ass",
            "Tide.pt-BR.Studio.srt",
            "Tide 2.en.srt",
            "Tide.nfo",
        ] {
            File::create(directory.path().join(name))?;
        }
        let found = subtitles(&directory.path().join("Tide.mkv"))?;
        let told: Vec<_> = found
            .iter()
            .map(|it| {
                let language = it.language.clone().map(String::from);
                (language, it.purpose, it.is_forced, &it.title[..])
            })
            .collect();
        let language = |code: &str| Some(code.to_owned());
        assert_eq!(
            told,
            [
                (language("en"), Purpose::Impaired, false, ""),
                (language("fr"), Purpose::Everyone, true, ""),
                (language("pt-BR"), Purpose::Everyone, false, "Studio"),
                (None, Purpose::Everyone, false, ""),
            ]
        );
        Ok(())
    }
}

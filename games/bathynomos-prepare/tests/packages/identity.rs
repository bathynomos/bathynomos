//! What files are, whatever their names.

use std::fs;
use std::io::Write as _;
use std::path::Path;

use bathynomos_prepare::{
    Beside, GameNumber, Identifier, Identity, Interrupt, Kind, SystemId, search,
};
use bathynomos_test_n3ds::{ADD_ON, GAME, Title, UPDATE, program};

use crate::player::TestResult;

const QUEST: u32 = 0x0012_3400;

#[test]
fn an_encrypted_title_says_its_game_its_name_and_its_version() -> TestResult {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("a.cia");
    let content = program(QUEST);
    let mut identifier = Identifier::new(folder.path(), "fr");
    let mut of = |kind| {
        let title = Title {
            kind,
            game: QUEST,
            version: 1 << 10 | 2 << 4,
            contents: &[(0, &content)],
            absent: &[],
            name: Some("Star Quest"),
            encrypted: true,
        };
        fs::write(&path, title.build())?;
        Ok::<_, std::io::Error>(identifier.file(&path))
    };
    let game = Identity {
        system: Some(SystemId::N3ds),
        title: Some("Star Quest".into()),
        english: Some("Star Quest".into()),
        game: Some(GameNumber(QUEST.into())),
        beside: None,
    };
    let beside = |kind| {
        Some(Beside {
            kind,
            version: 1 << 10 | 2 << 4,
            shown_version: "1.2.0".into(),
        })
    };
    assert_eq!(of(GAME)?, game);
    let update = Identity {
        beside: beside(Kind::Update),
        ..game.clone()
    };
    assert_eq!(of(UPDATE)?, update);
    let add_on = Identity {
        beside: beside(Kind::AddOn),
        ..game
    };
    assert_eq!(of(ADD_ON)?, add_on);
    Ok(())
}

#[test]
fn an_update_in_an_archive_says_its_game_too() -> TestResult {
    let folder = tempfile::tempdir()?;
    let title = Title {
        kind: UPDATE,
        game: QUEST,
        version: 1,
        contents: &[(0, &program(QUEST))],
        absent: &[],
        name: None,
        encrypted: false,
    };
    let mut archive = zip::ZipWriter::new(fs::File::create(folder.path().join("a.zip"))?);
    archive.start_file("Quest.cia", zip::write::SimpleFileOptions::default())?;
    archive.write_all(&title.build())?;
    archive.finish()?;

    let interrupt = Interrupt::new();
    let found = search(folder.path(), &[], Path::new("none"), &interrupt)?.ok_or("stopped")?;
    let known = Identifier::new(folder.path(), "fr").game(&found.games[0], &interrupt);
    assert_eq!(known.game, Some(GameNumber(QUEST.into())));
    assert_eq!(known.beside.map(|it| it.kind), Some(Kind::Update));
    Ok(())
}

/// The title of the only game in `folder`.
fn title_in(folder: &Path, catalog: &Path) -> Result<Option<String>, Box<dyn std::error::Error>> {
    let interrupt = Interrupt::new();
    let found = search(folder, &[], Path::new("none"), &interrupt)?.ok_or("stopped")?;
    let [game] = &found.games[..] else {
        return Err("not one game".into());
    };
    Ok(Identifier::new(catalog, "fr").game(game, &interrupt).title)
}

#[test]
fn the_lists_name_what_does_not_name_itself() -> TestResult {
    let catalog = tempfile::tempdir()?;
    // The digest of `quest`.
    let quest = r#"game ( name "Star Quest (Europe)" rom ( name "a.gba" size 5 sha1 @ ) )"#;
    let digest = "1ac9fdfa53079585fe7cfc486f2bd2b933932b3f";
    fs::write(catalog.path().join("gba.dat"), quest.replace('@', digest))?;
    let disc = r#"game ( name "Night Race (Europe)" serial "RVL-RNRP-EUR" )"#;
    fs::write(catalog.path().join("wii.dat"), disc)?;

    let folder = tempfile::tempdir()?;
    fs::write(folder.path().join("x1.gba"), b"quest")?;
    assert_eq!(
        title_in(folder.path(), catalog.path())?.as_deref(),
        Some("Star Quest")
    );
    fs::write(folder.path().join("x1.gba"), b"other")?;
    assert_eq!(title_in(folder.path(), catalog.path())?, None);

    let folder = tempfile::tempdir()?;
    let mut disc = vec![0; 0x8000];
    disc[..4].copy_from_slice(b"RNRP");
    disc[0x18..0x1C].copy_from_slice(&[0x5D, 0x1C, 0x9E, 0xA3]);
    fs::write(folder.path().join("x2.iso"), disc)?;
    assert_eq!(
        title_in(folder.path(), catalog.path())?.as_deref(),
        Some("Night Race")
    );
    Ok(())
}

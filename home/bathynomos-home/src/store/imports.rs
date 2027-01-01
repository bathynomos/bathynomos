//! The games of the named directory, taken by the library of a real console.

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::{collections::BTreeSet, io};

use bathynomos_game_files::interrupt::Interrupt;
use bathynomos_library::{DISC_READER, Library};
use bathynomos_peer::{
    Device, DeviceKind, GameKey, GameList, Introduction, Item, Offer, Reception, Store as _,
};

use super::tests::{Home, TestResult};
use crate::shelf::tests::every_kind;

/// Has `console` take `game` from the service, file by file.
fn takes(console: &impl bathynomos_peer::Store, home: &Home, game: &GameKey) -> TestResult {
    let item = Item::Game(game.clone());
    let offer = home.store.offer(&item)?.ok_or("not offered")?;
    assert!(matches!(&offer, Offer::Game(offer) if offer.is_to_import()));
    let Reception::Missing(files) = console.receive(&home.own, offer)? else {
        return Err("refused".into());
    };
    for file in files {
        let mut source = home.store.source(&item, &file.digest)?;
        io::copy(&mut source, &mut console.sink(&item, &file.digest)?)?;
        console.received(&item, &file.digest)?;
    }
    Ok(console.commit(&item)?)
}

#[test]
fn a_console_imports_every_kind_of_game_and_tells_of_the_same_version() -> TestResult {
    let mut home = Home::new()?;
    for (path, bytes) in every_kind() {
        let path = home.data("named").join(path);
        fs::create_dir_all(path.parent().ok_or("no parent")?)?;
        fs::write(path, bytes)?;
    }
    home.settle()?;
    assert!(home.store.look(&Interrupt::new())?.is_some());
    let offered = home.own_games()?;
    assert_eq!(offered.len(), 5);

    let directory = tempfile::tempdir()?;
    let data = directory.path().join("data");
    fs::create_dir(&data)?;
    let catalog = directory.path().join("catalog");
    let library = Arc::new(Library::open(&data, &catalog, Path::new(DISC_READER))?);
    let keys = home.store.keys()?;
    let kind = DeviceKind::HomeService;
    let said = Introduction::new(&keys.identity, &keys.transport, kind, "Attic");
    let service = Device {
        key: said.key,
        transport: keys.transport.public(),
        proof: said.proof,
        kind,
        name: said.name,
        version: 1,
    };
    library.change_devices(|list, key| list.add(key, &service).map(drop))??;
    let console = bathynomos_library::HomeStore::new(Arc::clone(&library));
    let list = home.store.games(&home.own)?.ok_or("no list")?;
    console.learn_games(&home.own, list)?;
    for game in &offered {
        assert!(library.want_game(&game.key)?);
        takes(&console, &home, &game.key).map_err(|error| format!("{}: {error}", game.title))?;
    }
    assert!(library.wanted_games()?.is_empty());

    library.list_games(&|| false)?;
    let own = library.home_transport().and(library.introduction())?.key;
    let told = console.games(&own)?.ok_or("no list")?;
    let told = GameList::said_by(&own, &told).ok_or("not signed")?.games;
    let known = |games: &[bathynomos_peer::ListedGame]| -> BTreeSet<_> {
        let known = games.iter();
        known
            .map(|game| (game.key.clone(), game.system.clone(), game.size))
            .collect()
    };
    assert_eq!(known(&told), known(&offered));
    Ok(())
}

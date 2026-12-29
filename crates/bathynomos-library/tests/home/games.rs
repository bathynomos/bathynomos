//! The page of all the games, and a game that goes from one console to another.

use std::collections::BTreeSet;
use std::fs;
use std::io::Write as _;
use std::time::Duration;

use bathynomos_games::{GameId, SystemId};
use bathynomos_library::{CanRun, ElsewhereGame, FriendConsole};
use bathynomos_peer::{
    CoverSize, GameKey, GameList, GameOffer, Item, ListedGame, Offer, Reception, Store as _,
    StoreError,
};
use bathynomos_save::{Contents, Digest, Entry};
use bathynomos_test_n3ds::{Title, UPDATE};
use serde_json::{Value, json};

use crate::console::{Console, TestResult, assert_settled, exchange, home};
use crate::installer::{inno_setup, nsis};
use crate::iso::{SECTOR, playstation};
use crate::program::program;

/// A cover of one colour.
fn cover(side: u32) -> TestResult<Vec<u8>> {
    let mut image = Vec::new();
    let mut encoder = png::Encoder::new(&mut image, side, side);
    encoder.set_color(png::ColorType::Rgb);
    let mut writer = encoder.write_header()?;
    let points = usize::try_from(side * side)?;
    writer.write_image_data(&[200, 30, 40].repeat(points))?;
    writer.finish()?;
    Ok(image)
}

/// The image of a disc, another one for each `number`.
fn disc(number: u8) -> Vec<u8> {
    [playstation(), vec![number; SECTOR]].concat()
}

fn sheet(file: &str) -> Vec<u8> {
    format!("FILE \"{file}\" BINARY\n  TRACK 01 MODE1/2048\n    INDEX 01 00:00:00\n").into_bytes()
}

fn elsewhere(console: &Console) -> TestResult<Vec<ElsewhereGame>> {
    Ok(console.library.games_elsewhere(&|_| true)?)
}

/// The game as `console` would give it.
fn offer_of(console: &Console, key: &GameKey) -> TestResult<GameOffer> {
    match console.store.offer(&Item::Game(key.clone()))? {
        Some(Offer::Game(offer)) => Ok(offer),
        _ => Err("no offer".into()),
    }
}

/// Checks that what was noted of `games` as they came is what their files say.
fn tells_the_same_once_read(console: Console, games: &[GameId]) -> TestResult<Console> {
    let keys = |console: &Console| -> TestResult<Vec<GameKey>> {
        games.iter().map(|game| console.listed(game)).collect()
    };
    let noted = keys(&console)?;
    let console = console.restarted(|data| {
        let db = rusqlite::Connection::open(data.join("library/library.sqlite"))?;
        db.execute("DELETE FROM game_states", [])?;
        Ok(())
    })?;
    assert_eq!(keys(&console)?, noted);
    Ok(console)
}

/// Takes the game `game` of `from` as a player who asks for it, and checks that it is the same
/// there and tells of itself in the same way.
fn takes(to: &Console, from: &Console, game: &GameId) -> TestResult {
    let key = from.listed(game)?;
    assert!(to.library.want_game(&key)?);
    to.fetch(from, &Item::Game(key.clone()))?;
    let (there, here) = (from.library.game(game)?, to.library.game(game)?);
    let (there, here) = (there.ok_or("not there")?, here.ok_or("not here")?);
    assert_eq!(
        (here.system, &here.title, here.size, here.installed),
        (there.system, &there.title, there.size, there.installed)
    );
    assert_eq!(offer_of(to, &key)?.record, offer_of(from, &key)?.record);
    let files = here.reachable_files()?;
    assert!(files.content.is_file());
    assert_eq!(
        files.disc_numbers()?,
        there.reachable_files()?.disc_numbers()?
    );
    assert!(to.library.wanted_games()?.is_empty());
    Ok(())
}

#[test]
fn the_games_of_the_others_are_listed_with_who_has_them() -> TestResult {
    let (salon, bedroom) = home()?;
    let game = salon.import(
        &[("Quest.gba", &[1; 4096]), ("Quest.png", &cover(600)?)],
        SystemId::Gba,
    )?;
    let both = salon.import_gba(2)?;
    bedroom.import_gba(2)?;
    // Nothing is told of a game before its files were read.
    exchange(&salon, &bedroom)?;
    assert!(elsewhere(&bedroom)?.is_empty());
    assert!(salon.library.list_games(&|| false)?);
    assert!(!salon.library.list_games(&|| false)?);
    exchange(&salon, &bedroom)?;

    let games = elsewhere(&bedroom)?;
    assert_eq!(games.len(), 1);
    assert_ne!(games[0].game, both);
    assert_eq!(games[0].game, game);
    assert_eq!(games[0].title, "Quest");
    assert_eq!(games[0].system, Some(SystemId::Gba));
    assert_eq!(games[0].can_run, CanRun::Yes);
    assert_eq!(games[0].plays, []);
    let version = &games[0].versions[0];
    assert_eq!(version.size, 4096);
    assert_eq!(version.devices, [salon.key()?]);
    assert!(!version.is_wanted);
    assert_eq!(
        bedroom.library.games_elsewhere(&|_| false)?[0].can_run,
        CanRun::No
    );
    let small = bedroom
        .library
        .home_cover(&version.key, CoverSize::Small)?
        .ok_or("no cover")?;
    assert!(fs::metadata(small)?.len() < cover(600)?.len() as u64);

    // The console is off, or was started again: the page is the same.
    let bedroom = bedroom.restarted(|_| Ok(()))?;
    assert_eq!(elsewhere(&bedroom)?, games);
    assert!(
        bedroom
            .library
            .home_cover(&version.key, CoverSize::Small)?
            .is_some()
    );

    salon.library.set_shows_games(false)?;
    exchange(&salon, &bedroom)?;
    assert!(elsewhere(&bedroom)?.is_empty());
    Ok(())
}

#[test]
fn a_game_that_was_played_on_two_consoles_tells_of_both() -> TestResult {
    let (salon, bedroom) = home()?;
    let game = salon.import_gba(1)?;
    assert_eq!(bedroom.import_gba(1)?, game);
    bedroom.play(&game, b"here")?;
    salon.play(&game, b"there")?;
    bedroom.library.remove(&game, |_| {})?;
    salon.library.list_games(&|| false)?;
    exchange(&salon, &bedroom)?;
    let games = elsewhere(&bedroom)?;
    let [play] = &games[0].plays[..] else {
        return Err(format!("{:?}", games[0].plays).into());
    };
    assert_eq!(play.profile, bedroom.player);
    assert_eq!(play.time, Duration::from_secs(2 * 3600));
    assert!([salon.key()?, bedroom.key()?].contains(&play.console));
    Ok(())
}

#[test]
fn the_list_has_a_new_revision_at_each_change_even_without_its_database() -> TestResult {
    let (salon, bedroom) = home()?;
    let revision = |console: &Console| -> TestResult<u64> {
        console.library.list_games(&|| false)?;
        Ok(console.list()?.revision)
    };
    let mut last = revision(&salon)?;
    let game = salon.import_gba(1)?;
    for change in 0..3 {
        match change {
            0 => {}
            1 => drop(salon.library.remove(&game, |_| {})?),
            _ => drop(salon.import_gba(2)?),
        }
        let now = revision(&salon)?;
        assert!(now > last);
        assert_eq!(revision(&salon)?, now);
        last = now;
    }
    bedroom.learn_from(&salon)?;
    let salon =
        salon.restarted(|data| Ok(fs::remove_file(data.join("library/library.sqlite"))?))?;
    assert!(revision(&salon)? > last);
    bedroom.learn_from(&salon)?;
    let games = elsewhere(&bedroom)?.len();
    assert_eq!(games, salon.library.games()?.len());
    // A list from before is not taken for a new one.
    let mut old = salon.list()?;
    old.revision = 1;
    old.games.clear();
    let known = bedroom.store.overview()?.games;
    bedroom
        .store
        .learn_games(&salon.key()?, old.sign(&salon.identity()?)?)?;
    assert_eq!(bedroom.store.overview()?.games, known);

    // Restored from an old disk, the console passes what the others know of its list.
    let own = salon.key()?;
    let before = fs::read(salon.data().join("home/device.json"))?;
    salon.import_gba(3)?;
    let last = revision(&salon)?;
    let known = salon.list()?.sign(&salon.identity()?)?;
    let salon = salon.restarted(|data| Ok(fs::write(data.join("home/device.json"), before)?))?;
    salon.store.learn_games(&own, known)?;
    assert!(revision(&salon)? > last);
    Ok(())
}

#[test]
fn a_game_of_one_file_goes_to_another_console_with_its_cover() -> TestResult {
    let (salon, bedroom) = home()?;
    let game = salon.import(
        &[("Quest.gba", &[1; 4096]), ("Quest.png", &cover(300)?)],
        SystemId::Gba,
    )?;
    salon.play(&game, b"progress")?;
    let key = salon.listed(&game)?;
    exchange(&salon, &bedroom)?;
    let full = salon
        .store
        .cover(&key, CoverSize::Full)?
        .ok_or("no cover")?;
    assert_eq!(full, cover(300)?);
    bedroom.store.learn_cover(&key, CoverSize::Full, full)?;
    takes(&bedroom, &salon, &game)?;
    let here = bedroom.library.game(&game)?.ok_or("no game")?;
    assert_eq!(fs::read(here.cover.ok_or("no cover")?)?, cover(300)?);
    assert!(elsewhere(&bedroom)?.is_empty());
    // Its save was carried, and is there at the first start.
    bedroom.library.waiting_saves(&bedroom.player, &game)?;
    assert_eq!(bedroom.progress(&game)?.as_deref(), Some(&b"progress"[..]));
    let again = bedroom.take(&salon, Offer::Game(offer_of(&salon, &key)?))?;
    assert_eq!(again, Reception::AlreadyHere);
    Ok(())
}

#[test]
fn games_of_several_files_go_to_another_console() -> TestResult {
    let (salon, bedroom) = home()?;
    let windows = salon.import(
        &[
            ("Quest/Quest.exe", &program(0x200)),
            ("Quest/data/one.bin", b"same"),
            ("Quest/data/two.bin", b"same"),
            ("Quest/empty", b""),
        ],
        SystemId::Pc,
    )?;
    let one = salon.import(
        &[("Solo.cue", &sheet("Solo.bin")), ("Solo.bin", &disc(9))],
        SystemId::Ps1,
    )?;
    let set = [
        ("Saga (Disc 1).cue", sheet("Saga (Disc 1).bin")),
        ("Saga (Disc 1).bin", disc(1)),
        ("Saga (Disc 2).cue", sheet("Saga (Disc 2).bin")),
        ("Saga (Disc 2).bin", disc(2)),
        ("Saga (Disc 3).cue", sheet("Saga (Disc 3).bin")),
        ("Saga (Disc 3).bin", disc(3)),
    ];
    let set: Vec<_> = set.iter().map(|(path, b)| (*path, b.as_slice())).collect();
    // Two discs, that the third one completes: the game keeps the id of the two.
    let two = salon.import(&set[..4], SystemId::Ps1)?;
    let three = salon.import(&set, SystemId::Ps1)?;
    assert_eq!(two, three);
    for game in [&windows, &one, &three] {
        takes(&bedroom, &salon, game)?;
    }
    let bedroom = tells_the_same_once_read(bedroom, &[windows, one, three])?;
    let files = bedroom.library.game(&three)?.ok_or("no game")?;
    assert_eq!(files.reachable_files()?.disc_numbers()?, [1, 2, 3]);
    // The digests of its discs came with it: a set that is imported here finds the game.
    let whole = bedroom.import(&set, SystemId::Ps1);
    assert!(whole.is_err(), "it is on the console already");
    Ok(())
}

/// A folder of Quest at `version`.
fn folder(version: &[u8]) -> [(&'static str, Vec<u8>); 2] {
    [
        ("Quest/Quest.exe", program(0x200)),
        ("Quest/version", version.to_vec()),
    ]
}

fn import(console: &Console, files: &[(&str, Vec<u8>)], system: SystemId) -> TestResult<GameId> {
    let files: Vec<_> = files.iter().map(|(path, it)| (*path, &**it)).collect();
    console.import(&files, system)
}

/// The numbers of two games of the Nintendo 3DS.
const QUEST: u32 = 0x0ff3_ff00;
const OTHER: u32 = 0x0ff3_fe00;

fn update_of(game: u32) -> Vec<u8> {
    Title {
        kind: UPDATE,
        game,
        version: 1 << 10,
        contents: &[(0, &bathynomos_test_n3ds::program(game))],
        absent: &[],
        name: None,
        encrypted: false,
    }
    .build()
}

#[test]
fn a_game_of_an_installer_goes_with_what_it_registered() -> TestResult {
    for installer in [nsis(), inno_setup()] {
        let (salon, bedroom) = home()?;
        let game = import(&salon, &[("setup_quest.exe", installer)], SystemId::Pc)?;
        takes(&bedroom, &salon, &game)?;
        let additions = bedroom.library.additions(&game)?;
        assert_eq!(additions.version.as_deref(), Some("1.0"));
        assert_eq!(additions, salon.library.additions(&game)?);
        tells_the_same_once_read(bedroom, &[game])?;
    }
    Ok(())
}

#[test]
fn a_game_goes_with_what_was_added_to_it() -> TestResult {
    let (salon, bedroom) = home()?;
    let windows = import(&salon, &folder(b"1.0"), SystemId::Pc)?;
    let first = salon.listed(&windows)?;
    assert_eq!(import(&salon, &folder(b"1.1"), SystemId::Pc)?, windows);
    assert_ne!(salon.listed(&windows)?, first);
    let cartridge = bathynomos_test_n3ds::program(QUEST);
    let n3ds = import(&salon, &[("Quest.cxi", cartridge)], SystemId::N3ds)?;
    let updated = import(&salon, &[("update.cia", update_of(QUEST))], SystemId::N3ds)?;
    assert_eq!(updated, n3ds);
    for game in [&windows, &n3ds] {
        takes(&bedroom, &salon, game)?;
        let (here, there) = (
            bedroom.library.additions(game)?,
            salon.library.additions(game)?,
        );
        assert_eq!(here.added.len(), 1);
        assert_eq!((here.version, here.added), (there.version, there.added));
        // The way back stays where it is.
        assert!(here.previous.is_none() && there.previous.is_some());
    }
    let bedroom = tells_the_same_once_read(bedroom, &[windows, n3ds])?;
    // What came is known by what was added, as if it had been imported here.
    assert!(import(&bedroom, &folder(b"1.1"), SystemId::Pc).is_err());

    salon.library.set_open_games(Some([].into()));
    salon.library.go_back(&windows)?;
    assert_eq!(salon.listed(&windows)?, first);
    Ok(())
}

#[test]
fn what_is_said_to_be_added_is_checked() -> TestResult {
    let (salon, bedroom) = home()?;
    let game = import(&salon, &folder(b"1.0"), SystemId::Pc)?;
    import(&salon, &folder(b"1.1"), SystemId::Pc)?;
    let offer = offer_of(&salon, &salon.listed(&game)?)?;
    let lies: [Lie<'_>; 6] = [
        &|offer| offer["record"]["state"]["format"] = json!(2),
        &|offer| offer["record"]["state"]["program"] = json!("version"),
        &|offer| offer["record"]["state"]["name"] = json!("Quest\u{202e}"),
        &|offer| offer["record"]["state"]["additions"][0]["digest"] = json!("1.1"),
        &|offer| offer["record"]["state"]["additions"][0]["file"] = json!("../Quest"),
        &|offer| {
            offer["record"]["state"]["additions"][0]["title"] =
                json!({"kind": "update", "file": "version"});
        },
    ];
    for (index, lie) in lies.into_iter().enumerate() {
        let offer = changed(&offer, lie)?;
        assert!(bedroom.library.want_game(&offer.listed.key)?);
        let answer = bedroom.store.receive(&salon.key()?, Offer::Game(offer))?;
        assert_eq!(answer, Reception::Refused, "{index}");
    }
    // The files are not those of the version that is said to have come.
    let offer = changed(&offer, |offer| {
        offer["record"]["state"]["origin"] = json!(GameId::from_digest([7; 32]).to_string());
    })?;
    assert!(bedroom.take(&salon, Offer::Game(offer)).is_err());
    assert!(bedroom.library.games()?.is_empty());
    Ok(())
}

#[test]
fn an_update_is_held_against_its_game() -> TestResult {
    let (salon, bedroom) = home()?;
    let cartridge = bathynomos_test_n3ds::program(QUEST);
    let game = import(&salon, &[("Quest.cxi", cartridge)], SystemId::N3ds)?;
    import(&salon, &[("update.cia", update_of(QUEST))], SystemId::N3ds)?;
    let offer = offer_of(&salon, &salon.listed(&game)?)?;
    let outside = changed(&offer, |offer| {
        offer["record"]["state"]["additions"][0]["title"]["file"] = json!("/dev/zero");
    })?;
    assert!(bedroom.library.want_game(&outside.listed.key)?);
    let answer = bedroom.store.receive(&salon.key()?, Offer::Game(outside))?;
    assert_eq!(answer, Reception::Refused);
    let lies: [Lie<'_>; 3] = [
        &|added| added["title"]["kind"] = json!("add-on"),
        &|added| added["title"]["file"] = json!("another"),
        &|added| added["digest"] = json!(GameId::from_digest([7; 32]).to_string()),
    ];
    for lie in lies {
        let offer = changed(&offer, |offer| {
            lie(&mut offer["record"]["state"]["additions"][0]);
        })?;
        assert!(bedroom.take(&salon, Offer::Game(offer)).is_err());
    }

    // The same update beside another game.
    let other = bathynomos_test_n3ds::program(OTHER);
    let digest = Digest::of(&other);
    let entry = offer.record["entry"].as_str().ok_or("no entry")?.to_owned();
    let mut offer = changed(&offer, |offer| {
        let file = &mut offer["contents"][format!("content/{entry}")]["file"];
        (file["digest"], file["size"]) = (json!(digest), json!(other.len()));
    })?;
    offer.listed.key.game = GameId::from_digest(*digest.as_bytes());
    assert!(bedroom.library.want_game(&offer.listed.key)?);
    let item = Item::Game(offer.listed.key.clone());
    bedroom.store.receive(&salon.key()?, Offer::Game(offer))?;
    for bytes in [other, update_of(QUEST)] {
        let digest = Digest::of(&bytes);
        bedroom.store.sink(&item, &digest)?.write_all(&bytes)?;
        bedroom.store.received(&item, &digest)?;
    }
    assert!(matches!(
        bedroom.store.commit(&item),
        Err(StoreError::Damaged)
    ));
    assert!(bedroom.library.games()?.is_empty());
    Ok(())
}

#[test]
fn a_game_of_an_installer_that_nothing_starts_is_refused() -> TestResult {
    const NOTE: &str = "drive_c/proton_shortcuts/Quest.desktop";
    let (salon, bedroom) = home()?;
    let game = import(&salon, &[("setup_quest.exe", nsis())], SystemId::Pc)?;
    let offer = changed(&offer_of(&salon, &salon.listed(&game)?)?, |offer| {
        offer["record"]["entry"] = json!(NOTE);
        offer["record"]["state"]["program"] = json!(NOTE);
    })?;
    assert!(bedroom.library.want_game(&offer.listed.key)?);
    assert!(bedroom.take(&salon, Offer::Game(offer)).is_err());
    assert!(bedroom.library.games()?.is_empty());
    Ok(())
}

#[test]
fn what_was_added_here_to_a_game_stays_its_own() -> TestResult {
    let (salon, bedroom) = home()?;
    let own = import(&bedroom, &folder(b"1.0"), SystemId::Pc)?;
    import(&bedroom, &folder(b"1.1"), SystemId::Pc)?;
    let [_, newer] = folder(b"1.1").map(|(_, bytes)| *Digest::of(&bytes).as_bytes());
    let program = *Digest::of(&program(0x200)).as_bytes();
    let newer = GameId::of_files(vec![program, newer]);

    let game = import(&salon, &[("setup_quest.exe", nsis())], SystemId::Pc)?;
    let offer = changed(&offer_of(&salon, &salon.listed(&game)?)?, |offer| {
        offer["record"]["state"]["additions"] = json!([{
            "name": "Quest", "added": 0, "file": "Quest", "size": 1, "digest": newer.to_string(),
        }]);
    })?;
    assert!(bedroom.library.want_game(&offer.listed.key)?);
    bedroom.take(&salon, Offer::Game(offer))?;
    assert!(bedroom.library.game(&game)?.is_some());
    let bedroom = bedroom.restarted(|_| Ok(()))?;
    bedroom.library.remove(&own, |_| {})?;
    assert_eq!(import(&bedroom, &folder(b"1.1"), SystemId::Pc)?, own);
    Ok(())
}

#[test]
fn a_game_whose_record_is_damaged_hides_no_other() -> TestResult {
    let (salon, _) = home()?;
    let game = import(&salon, &[("setup_quest.exe", nsis())], SystemId::Pc)?;
    let record = format!("library/games/{game}/additions.toml");
    fs::write(salon.data().join(record), "damaged")?;
    let others = [salon.import_gba(1)?, salon.import_gba(2)?];
    for other in others {
        salon.listed(&other)?;
    }
    assert!(salon.listed(&game).is_err());
    Ok(())
}

#[test]
fn only_a_game_that_was_asked_for_is_taken() -> TestResult {
    let (salon, bedroom) = home()?;
    let game = salon.import_gba(1)?;
    let key = salon.listed(&game)?;
    exchange(&salon, &bedroom)?;
    let offer = Offer::Game(offer_of(&salon, &key)?);
    let refused = bedroom.take(&salon, offer.clone())?;
    assert_eq!(refused, Reception::Refused);
    assert!(!bedroom.store.take_game(&salon.key()?, &key)?);
    assert!(!salon.store.remove_game(&key)?);
    assert!(salon.store.keeps_game(&key)?);

    assert!(bedroom.library.want_game(&key)?);
    let bedroom = bedroom.restarted(|_| Ok(()))?;
    assert_eq!(bedroom.library.wanted_games()?, std::slice::from_ref(&key));
    assert_eq!(bedroom.store.wanted()?, std::slice::from_ref(&key));
    assert!(elsewhere(&bedroom)?[0].versions[0].is_wanted);
    bedroom.library.unwant_game(&key)?;
    assert!(bedroom.store.wanted()?.is_empty());
    assert_eq!(bedroom.take(&salon, offer)?, Reception::Refused);
    Ok(())
}

#[test]
fn a_friend_sends_a_game_once_the_player_accepts_it() -> TestResult {
    let (friend, console) = (Console::new("Friend")?, Console::new("Salon")?);
    let game = friend.import_gba(1)?;
    let key = friend.listed(&game)?;
    let device = friend.device()?;
    let sender = friend.key()?;
    console.library.want_game(&key)?;
    assert!(!console.store.take_game(&sender, &key)?);
    assert!(console.library.add_friend(&FriendConsole {
        key: device.key,
        transport: device.transport,
        name: device.name,
        seen: None,
    })?);
    assert!(
        !console.store.take_game(&sender, &key)?,
        "asked of the home"
    );
    let offer = Offer::Game(offer_of(&friend, &key)?);
    let refused = console.store.receive(&sender, offer)?;
    assert!(matches!(refused, Reception::Refused));

    let sent = friend.library.game_to_send(&game)?.ok_or("not to send")?;
    assert!(console.library.accept_game(&sent, &sender)?);
    assert!(console.store.take_game(&sender, &key)?);
    console.library.unwant_game(&key)?;
    assert!(!console.store.take_game(&sender, &key)?);
    assert!(console.library.accept_game(&sent, &sender)?);
    console.fetch(&friend, &Item::Game(key))?;
    assert!(console.library.game(&game)?.is_some());
    Ok(())
}

#[test]
fn a_game_that_was_removed_meanwhile_is_gone() -> TestResult {
    let (salon, bedroom) = home()?;
    let game = salon.import_gba(1)?;
    let key = salon.listed(&game)?;
    exchange(&salon, &bedroom)?;
    bedroom.library.want_game(&key)?;
    let offer = offer_of(&salon, &key)?;
    let item = Item::Game(key);
    let Reception::Missing(missing) = bedroom.store.receive(&salon.key()?, Offer::Game(offer))?
    else {
        return Err("nothing is missing".into());
    };
    assert!(salon.library.remove(&game, |_| {})?);
    assert!(salon.store.offer(&item)?.is_none());
    let source = salon.store.source(&item, &missing[0].digest);
    assert!(matches!(source, Err(StoreError::Gone)));
    Ok(())
}

#[test]
fn a_game_that_was_cut_goes_on_after_a_start() -> TestResult {
    let (salon, bedroom) = home()?;
    let game = salon.import_gba(1)?;
    let key = salon.listed(&game)?;
    exchange(&salon, &bedroom)?;
    bedroom.library.want_game(&key)?;
    let offer = Offer::Game(offer_of(&salon, &key)?);
    let item = offer.item();
    let digest = Digest::from_bytes(*game.as_bytes());
    bedroom.store.receive(&salon.key()?, offer.clone())?;
    bedroom.store.sink(&item, &digest)?.write_all(&[1; 1000])?;
    let bedroom = bedroom.restarted(|_| Ok(()))?;
    bedroom.library.clear_leftovers()?;
    let Reception::Missing(missing) = bedroom.store.receive(&salon.key()?, offer.clone())? else {
        return Err("nothing is missing".into());
    };
    assert_eq!(missing[0].held, 1000);
    bedroom.store.sink(&item, &digest)?.write_all(&[1; 3096])?;
    bedroom.store.received(&item, &digest)?;
    // Whole, and cut before it was put in the library.
    let bedroom = bedroom.restarted(|_| Ok(()))?;
    assert_eq!(
        bedroom.store.receive(&salon.key()?, offer)?,
        Reception::Missing(Vec::new())
    );
    // With what the last try had laid out.
    let incoming = bedroom.data().join("library/incoming/home");
    let of_the_game = fs::read_dir(&incoming)?.next().ok_or("nothing")??.path();
    fs::create_dir(of_the_game.join("game"))?;
    fs::write(of_the_game.join("game/half"), b"half")?;
    bedroom.store.commit(&item)?;
    assert!(bedroom.library.game(&game)?.is_some());
    assert_eq!(fs::read_dir(incoming)?.count(), 0);
    let bedroom = bedroom.restarted(|_| Ok(()))?;
    let files = bedroom.library.game(&game)?.ok_or("no game")?;
    assert_eq!(fs::read(&files.reachable_files()?.content)?, [1; 4096]);
    Ok(())
}

/// The offer after `change` to what is sent of it, its version being that of its files.
fn changed(offer: &GameOffer, change: impl FnOnce(&mut Value)) -> TestResult<GameOffer> {
    let mut sent = serde_json::to_value(offer)?;
    change(&mut sent);
    let mut offer: GameOffer = serde_json::from_value(sent)?;
    offer.listed.key.version = offer.contents.digest();
    Ok(offer)
}

type Lie<'a> = &'a dyn Fn(&mut Value);

#[test]
fn hostile_games_are_refused_before_a_byte_comes() -> TestResult {
    let (salon, bedroom) = home()?;
    let game = salon.import(
        &[
            ("Quest/Quest.exe", &program(0x200)),
            ("Quest/data.bin", b"data"),
        ],
        SystemId::Pc,
    )?;
    let one = salon.import_gba(1)?;
    let (key, one) = (salon.listed(&game)?, salon.listed(&one)?);
    let (several, one) = (offer_of(&salon, &key)?, offer_of(&salon, &one)?);
    let from = salon.key()?;
    let answer = |offer: GameOffer| -> TestResult<Reception> {
        assert!(bedroom.library.want_game(&offer.listed.key)?);
        Ok(bedroom.store.receive(&from, Offer::Game(offer))?)
    };
    let file = json!({"file": {"digest": Digest::of(b"x"), "size": 1, "is_executable": false}});
    let link = json!({"link": {"target": "/etc/passwd"}});
    for path in ["../x", "/x", "content/../x"] {
        assert!(changed(&several, |offer| offer["contents"][path] = file.clone()).is_err());
    }
    let lies: [(_, Lie<'_>); 12] = [
        (&several, &|offer| {
            offer["contents"]["beside"] = file.clone()
        }),
        (&several, &|offer| {
            offer["contents"]["additions.toml"] = file.clone();
        }),
        (&several, &|offer| {
            offer["contents"]["content/link"] = link.clone();
        }),
        (&several, &|offer| {
            offer["contents"]["content/Quest.EXE"] = file.clone();
        }),
        (&several, &|offer| {
            offer["contents"]["content/gone"] = json!("hidden");
        }),
        (&several, &|offer| {
            offer["record"]["entry"] = json!("other.exe")
        }),
        (&several, &|offer| {
            offer["record"]["entry"] = json!("../Quest.exe")
        }),
        (&several, &|offer| offer["record"]["more"] = json!(true)),
        (&several, &|offer| offer["system"] = json!("dreams")),
        (&several, &|offer| offer["save_format"] = json!("quest-2")),
        (&one, &|offer| offer["record"]["extension"] = json!("exe")),
        (&one, &|offer| offer["record"]["is_setup"] = json!(true)),
    ];
    for (index, (offer, lie)) in lies.into_iter().enumerate() {
        let answer = answer(changed(offer, lie)?)?;
        assert_eq!(answer, Reception::Refused, "{index}");
    }
    // A version that is not the one of its files.
    let mut lie = one.clone();
    lie.listed.key.version = Digest::of(b"another");
    assert_eq!(answer(lie)?, Reception::Refused);
    // One that no storage has room for.
    let huge = changed(&one, |offer| {
        offer["contents"]["game.gba"]["file"]["size"] = json!(1u64 << 60);
    })?;
    assert_eq!(answer(huge)?, Reception::NoRoom);
    assert!(matches!(answer(one)?, Reception::Missing(_)));
    Ok(())
}

#[test]
fn a_game_that_claims_the_id_of_another_is_no_game() -> TestResult {
    let (salon, bedroom) = home()?;
    let real = GameId::from_digest([7; 32]);
    let windows = salon.import(
        &[
            ("Quest/Quest.exe", &program(0x200)),
            ("Quest/data.bin", b"data"),
        ],
        SystemId::Pc,
    )?;
    let disc = salon.import(
        &[("Solo.cue", &sheet("Solo.bin")), ("Solo.bin", &disc(9))],
        SystemId::Ps1,
    )?;
    let one = salon.import_gba(1)?;
    for game in [windows, disc, one] {
        let mut offer = offer_of(&salon, &salon.listed(&game)?)?;
        offer.listed.key.game = real;
        let item = Item::Game(offer.listed.key.clone());
        assert!(bedroom.library.want_game(&offer.listed.key)?);
        let reception = bedroom
            .store
            .receive(&salon.key()?, Offer::Game(offer.clone()))?;
        let Reception::Missing(missing) = reception else {
            return Err(format!("{reception:?}").into());
        };
        let true_item = Item::Game(salon.listed(&game)?);
        for file in missing {
            let mut source = salon.store.source(&true_item, &file.digest)?;
            std::io::copy(&mut source, &mut bedroom.store.sink(&item, &file.digest)?)?;
            bedroom.store.received(&item, &file.digest)?;
        }
        assert!(matches!(
            bedroom.store.commit(&item),
            Err(StoreError::Damaged)
        ));
        bedroom.library.unwant_game(&offer.listed.key)?;
    }
    assert!(bedroom.library.games()?.is_empty());
    let left = fs::read_dir(bedroom.data().join("library/incoming/home"))?.count();
    assert_eq!(left, 0);
    Ok(())
}

#[test]
fn a_file_that_is_not_part_of_a_disc_is_not_taken_with_it() -> TestResult {
    let (salon, bedroom) = home()?;
    let game = salon.import(
        &[("Solo.cue", &sheet("Solo.bin")), ("Solo.bin", &disc(9))],
        SystemId::Ps1,
    )?;
    let offer = offer_of(&salon, &salon.listed(&game)?)?;
    let mut entries: std::collections::BTreeMap<String, Entry> = offer.contents.clone().into();
    let bytes = b"more";
    entries.insert(
        "content/more.exe".to_owned(),
        Entry::File {
            digest: Digest::of(bytes),
            size: 4,
            is_executable: true,
            meaning: None,
        },
    );
    let contents = Contents::try_from(entries)?;
    let mut lie = offer.clone();
    lie.listed.key.version = contents.digest();
    lie.contents = contents;
    let item = Item::Game(lie.listed.key.clone());
    bedroom.library.want_game(&lie.listed.key)?;
    let Reception::Missing(missing) = bedroom.store.receive(&salon.key()?, Offer::Game(lie))?
    else {
        return Err("nothing is missing".into());
    };
    for file in missing {
        let mut sink = bedroom.store.sink(&item, &file.digest)?;
        if file.digest == Digest::of(bytes) {
            sink.write_all(bytes)?;
        } else {
            let true_item = Item::Game(offer.listed.key.clone());
            std::io::copy(
                &mut salon.store.source(&true_item, &file.digest)?,
                &mut sink,
            )?;
        }
        bedroom.store.received(&item, &file.digest)?;
    }
    assert!(bedroom.store.commit(&item).is_err());
    assert!(bedroom.library.games()?.is_empty());
    Ok(())
}

#[test]
fn a_list_from_a_stranger_or_with_what_no_list_has_is_not_kept() -> TestResult {
    let (salon, bedroom) = home()?;
    let game = salon.import_gba(1)?;
    salon.listed(&game)?;
    let mut list = salon.list()?;
    let stranger = Console::new("Stranger")?;
    let signs = stranger.identity()?;
    bedroom
        .store
        .learn_games(&stranger.key()?, list.sign(&signs)?)?;
    bedroom
        .store
        .learn_games(&bedroom.key()?, list.sign(&bedroom.identity()?)?)?;
    // A list that another device made up, to keep out the true ones for ever.
    let last = GameList {
        revision: u64::MAX,
        ..list.clone()
    };
    bedroom
        .store
        .learn_games(&salon.key()?, last.sign(&signs)?)?;
    assert!(elsewhere(&bedroom)?.is_empty());

    let good = list.games[0].clone();
    let mut unknown = good.clone();
    unknown.key.game = GameId::from_digest([8; 32]);
    unknown.system = "dreams".to_owned();
    unknown.title = "Quest\u{202e}\n".to_owned();
    let mut endless = good.clone();
    endless.key.game = GameId::from_digest([9; 32]);
    endless.title = "a".repeat(1 << 20);
    list.games = vec![good, unknown, endless];
    bedroom
        .store
        .learn_games(&salon.key()?, list.sign(&salon.identity()?)?)?;
    let games = elsewhere(&bedroom)?;
    assert_eq!(games.len(), 2);
    let unknown = games
        .iter()
        .find(|game| game.system.is_none())
        .ok_or("the game of an unknown system is missing")?;
    assert_eq!(unknown.can_run, CanRun::NeedsNewerVersion);
    assert!(!unknown.title.contains(['\u{202e}', '\n']));
    Ok(())
}

#[test]
fn a_cover_that_is_not_the_one_announced_is_refused() -> TestResult {
    let (salon, bedroom) = home()?;
    let game = salon.import(
        &[("Quest.gba", &[1; 4096]), ("Quest.png", &cover(300)?)],
        SystemId::Gba,
    )?;
    let key = salon.listed(&game)?;
    bedroom.learn_from(&salon)?;
    let store = &bedroom.store;
    let small = store.cover(&key, CoverSize::Small)?.ok_or("no cover")?;
    for (size, image) in [
        (CoverSize::Small, cover(10)?),
        (CoverSize::Full, b"no image".to_vec()),
        (CoverSize::Full, vec![0; 9 << 20]),
    ] {
        assert!(store.learn_cover(&key, size, image).is_err());
    }
    assert_eq!(store.cover(&key, CoverSize::Small)?, Some(small));
    assert_eq!(store.cover(&key, CoverSize::Full)?, None);
    Ok(())
}

#[test]
fn a_set_with_two_ids_is_one_game() -> TestResult {
    let (salon, bedroom) = home()?;
    let files = [
        ("Saga (Disc 1).cue", sheet("Saga (Disc 1).bin")),
        ("Saga (Disc 1).bin", disc(1)),
        ("Saga (Disc 2).cue", sheet("Saga (Disc 2).bin")),
        ("Saga (Disc 2).bin", disc(2)),
    ];
    let files: Vec<_> = files
        .iter()
        .map(|(path, b)| (*path, b.as_slice()))
        .collect();
    let first = salon.import(&files[..2], SystemId::Ps1)?;
    let completed = salon.import(&files, SystemId::Ps1)?;
    let whole = bedroom.import(&files, SystemId::Ps1)?;
    assert_eq!(first, completed);
    assert_ne!(completed, whole);
    salon.play(&completed, b"one")?;
    salon
        .library
        .set_favourite(&salon.player, &completed, true)?;
    salon.listed(&completed)?;
    exchange(&salon, &bedroom)?;
    bedroom.library.waiting_saves(&bedroom.player, &whole)?;
    assert_eq!(bedroom.progress(&whole)?.as_deref(), Some(&b"one"[..]));
    assert!(bedroom.library.history(&bedroom.player)?[&whole].favourite);
    assert!(elsewhere(&bedroom)?.is_empty());
    bedroom.play(&whole, b"two")?;
    exchange(&salon, &bedroom)?;
    assert_eq!(salon.progress(&completed)?.as_deref(), Some(&b"two"[..]));
    let play = salon.library.history(&salon.player)?[&completed];
    assert_eq!(play.play_time.as_secs(), 7200);
    assert_settled(&salon, &bedroom)
}

#[test]
fn a_game_that_is_sent_is_no_larger_than_the_player_was_told() -> TestResult {
    let (salon, bedroom) = home()?;
    let game = salon.import_gba(1)?;
    salon.library.list_games(&|| false)?;
    let told = salon.library.game_to_send(&game)?.ok_or("not to send")?;
    let from = salon.key()?;
    let offer = Offer::Game(offer_of(&salon, &told.key)?);
    let smaller = ListedGame {
        size: told.size - 1,
        ..told.clone()
    };
    assert!(bedroom.library.accept_game(&smaller, &from)?);
    assert!(matches!(
        bedroom.store.receive(&from, offer)?,
        Reception::Refused
    ));
    assert!(bedroom.library.accept_game(&told, &from)?);
    let sent = Some((from, told.size));
    assert_eq!(bedroom.library.sender_of(&told.key)?, sent);
    bedroom.fetch(&salon, &Item::Game(told.key.clone()))?;
    assert!(bedroom.library.game(&game)?.is_some());
    assert_eq!(bedroom.library.sender_of(&told.key)?, None);
    Ok(())
}

#[test]
fn a_friend_gets_what_was_sent_to_it_until_it_is_forgotten() -> TestResult {
    let (console, friend) = (Console::new("Salon")?, Console::new("Friend")?);
    let game = console.import_gba(1)?;
    let (key, to) = (console.listed(&game)?, friend.key()?);
    console.library.give_game(&to, &key)?;
    console.library.give_game(&to, &key)?;
    let console = console.restarted(|_| Ok(()))?;
    let given = console.library.given_games()?;
    assert_eq!(given[&to], BTreeSet::from([key]));
    console.library.remove_friend(&to)?;
    assert!(console.library.given_games()?.is_empty());
    Ok(())
}

#[test]
fn a_game_with_a_name_that_others_refuse_stays() -> TestResult {
    let console = Console::new("Salon")?;
    let stays = console.import(&[("Quest/Quest.exe", &program(0x200))], SystemId::Pc)?;
    let files = console.library.game(&stays)?.and_then(|game| game.files);
    let directory = files.and_then(|files| files.content_dir);
    fs::write(directory.ok_or("no files")?.join("levels\\one"), b"level")?;
    let leaves = console.import_gba(2)?;
    for game in [&stays, &leaves] {
        assert!(!console.library.stays_here(game)?, "not read yet");
    }
    assert!(console.library.read_game_to_send(&stays)?.is_none());
    assert!(console.library.read_game_to_send(&leaves)?.is_some());
    assert!(console.library.stays_here(&stays)?);
    assert!(!console.library.stays_here(&leaves)?);
    Ok(())
}

#[test]
fn small_files_that_come_together_are_each_checked() -> TestResult {
    let (salon, bedroom) = home()?;
    let game = salon.import(
        &[
            ("Quest/Quest.exe", &program(0x200)),
            ("Quest/one", b"first"),
            ("Quest/two", b"second"),
        ],
        SystemId::Pc,
    )?;
    let key = salon.listed(&game)?;
    exchange(&salon, &bedroom)?;
    bedroom.library.want_game(&key)?;
    let item = Item::Game(key.clone());
    let from = salon.key()?;
    let offer = || -> TestResult<Vec<Digest>> {
        let offer = Offer::Game(offer_of(&salon, &key)?);
        let Reception::Missing(missing) = bedroom.store.receive(&from, offer)? else {
            return Err("nothing is missing".into());
        };
        Ok(missing.iter().map(|file| file.digest).collect())
    };
    let digests = offer()?;
    assert_eq!(digests.len(), 3);
    let (one, two) = (Digest::of(b"first"), Digest::of(b"second"));
    let learn = |digests: &[Digest], bytes: &[u8]| {
        (bedroom.store).learn_small_files(&item, digests, bytes.to_vec())
    };

    // One that was begun, by a program that still has it open.
    let mut begun = bedroom.store.sink(&item, &one)?;
    begun.write_all(b"fi")?;
    let learnt = learn(&[one, two], b"firstsecund");
    assert!(matches!(learnt, Err(StoreError::Damaged)));
    begun.write_all(b"xxx")?;
    let left = offer()?;
    assert!(!left.contains(&one), "the sound one is kept");
    assert!(left.contains(&two));
    for wrong in [&b"secon"[..], b"seconds"] {
        assert!(matches!(learn(&[two], wrong), Err(StoreError::Damaged)));
    }
    let other = Digest::of(b"other");
    assert!(matches!(learn(&[other], b"other"), Err(StoreError::Gone)));
    assert!(matches!(bedroom.store.commit(&item), Err(StoreError::Gone)));

    // One that is longer than when it was offered only spoils itself.
    let changed = salon
        .data()
        .join(format!("library/games/{game}/content/one"));
    fs::write(changed, b"first, and more")?;
    let given = salon.store.small_files(&item, &[one, two])?;
    assert_eq!(given, b"firstsecond");
    let given = salon.store.small_files(&item, &left)?;
    learn(&left, &given)?;
    bedroom.store.commit(&item)?;
    assert!(bedroom.library.game(&game)?.is_some());
    assert!(matches!(
        salon.store.small_files(&item, &[one, other]),
        Err(StoreError::Gone)
    ));
    Ok(())
}

//! What a console of the home that was stolen, or made to lie, cannot do to the saves of the
//! others.

use std::fs;
use std::io::Write as _;

use bathynomos_games::{GameId, SystemId};
use bathynomos_library::MAX_CARRIED_SAVE;
use bathynomos_peer::{Item, Offer, Reception, SaveKey, SaveOffer, Store as _};
use bathynomos_save::{Digest, Entry, LocalRecord, Record, Revision};
use serde_json::{Value, json};

use crate::console::{Console, TestResult, exchange, home, read_save};
use crate::program::program;
use crate::saves::{changed, choices, copy, earlier, offer_of, offer_with, with_a_save};

/// Gives `to` a save that `from` made up of the one that it has now.
fn send(
    to: &Console,
    from: &Console,
    game: &GameId,
    change: impl FnOnce(&mut Value),
) -> TestResult {
    let offer = changed(&offer_of(from, game)?, change)?;
    let item = Item::Save(offer.key());
    let Reception::Missing(missing) = to.store.receive(&from.key()?, Offer::Save(offer))? else {
        return Err("the save is not taken".into());
    };
    for file in missing {
        let bytes = fs::read_dir(from.save_dir(game))?
            .filter_map(|entry| fs::read(entry.ok()?.path()).ok())
            .find(|bytes| Digest::of(bytes) == file.digest)
            .ok_or("no such file")?;
        to.store.sink(&item, &file.digest)?.write_all(&bytes)?;
        to.store.received(&item, &file.digest)?;
    }
    Ok(to.store.commit(&item)?)
}

/// What each earlier save has, of a game or of an offer of one file.
fn history(console: &Console, game: &GameId) -> TestResult<Vec<Vec<u8>>> {
    let entries = console
        .data()
        .join("history")
        .join(console.player.to_string());
    let mut saves = Vec::new();
    for entry in fs::read_dir(entries.join(game.to_string()))? {
        let save = entry?.path().join("save");
        saves.extend(read_save(&save)?);
        saves.extend(fs::read(save.join("a")).ok());
    }
    Ok(saves)
}

#[test]
fn no_other_console_pushes_out_what_was_played_here() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    salon.play(&game, b"a hundred hours")?;
    exchange(&salon, &bedroom)?;
    let real = offer_of(&salon, &game)?;
    for round in 0..12u8 {
        bedroom.play(&game, &[round; 8])?;
        send(&salon, &bedroom, &game, |offer| {
            // Now as if it were the same run on the same console, now each time another one.
            if round % 2 == 0 {
                offer["record"]["made"] = json!(real.record.made);
            } else {
                offer["record"]["made"]["console"] = json!(real.record.made.console);
                offer["record"]["made"]["written"] = json!(i64::from(round) * 86_400 * 30);
            }
        })?;
        assert_eq!(salon.progress(&game)?, Some(vec![round; 8]));
    }
    let kept = history(&salon, &game)?;
    assert!(kept.contains(&b"a hundred hours".to_vec()));
    assert!(kept.len() <= 6, "{} saves are kept", kept.len());
    for session in 0..4u8 {
        salon.play(&game, &[100 + session; 8])?;
        assert!(history(&salon, &game)?.contains(&b"a hundred hours".to_vec()));
    }
    Ok(())
}

#[test]
fn saves_that_never_come_whole_make_room_for_the_next() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    bedroom.play(&game, b"other")?;
    let good = offer_of(&bedroom, &game)?;
    let from = bedroom.key()?;
    for byte in 0..40u8 {
        let file = Entry::File {
            digest: Digest::of(&[byte]),
            size: 1,
            is_executable: false,
            meaning: None,
        };
        let mut offer = offer_with(&good, &[("a", file)])?;
        offer.record.revision = Revision::from_all([&good.record.revision])?;
        let reception = salon.store.receive(&from, Offer::Save(offer))?;
        assert!(matches!(reception, Reception::Missing(_)));
    }
    let coming = fs::read_dir(salon.data().join("home/incoming"))?.count();
    assert_eq!(coming, 16);
    salon.learn_from(&bedroom)?;
    assert_eq!(salon.progress(&game)?.as_deref(), Some(&b"other"[..]));

    let endless = Entry::File {
        digest: Digest::of(b"endless"),
        size: 5 << 30,
        is_executable: false,
        meaning: None,
    };
    let mut offer = offer_with(&good, &[("a", endless)])?;
    offer.record.revision = Revision::from_all([])?;
    assert_eq!(
        salon.store.receive(&from, Offer::Save(offer))?,
        Reception::NoRoom
    );
    Ok(())
}

fn import_quest(console: &Console) -> TestResult<GameId> {
    console.import(
        &[
            ("Quest/Quest.exe", &program(0x200)),
            ("Quest/data.bin", b"data"),
        ],
        SystemId::Pc,
    )
}

/// Plays the game of [`import_quest`] to its end.
fn run(console: &Console, game: &GameId, text: &str) -> TestResult {
    let session = console.library.begin_session(&console.player, game)?;
    let home = session.ok_or("no such profile")?.save_dir.join("home");
    fs::create_dir_all(&home)?;
    fs::write(home.join("profile.sav"), text)?;
    Ok(console.library.end_session(&console.player, game, true)?)
}

fn file(content: &[u8], size: u64) -> Entry {
    Entry::File {
        digest: Digest::of(content),
        size,
        is_executable: false,
        meaning: None,
    }
}

/// An offer of one file, which comes from nothing.
fn apart(good: &SaveOffer, content: &[u8]) -> TestResult<SaveOffer> {
    let size = u64::try_from(content.len())?;
    let mut offer = offer_with(good, &[("a", file(content, size))])?;
    offer.record.revision = Revision::from_all([])?;
    Ok(offer)
}

/// Sends `offer`, whose one file holds `content`.
fn give(to: &Console, from: &Console, offer: SaveOffer, content: &[u8]) -> TestResult<Reception> {
    let item = Item::Save(offer.key());
    let reception = to.store.receive(&from.key()?, Offer::Save(offer))?;
    if let Reception::Missing(missing) = &reception {
        for file in missing {
            to.store.sink(&item, &file.digest)?.write_all(content)?;
            to.store.received(&item, &file.digest)?;
        }
        to.store.commit(&item)?;
    }
    Ok(reception)
}

#[test]
fn what_the_player_chose_against_stays_whoever_says_to_have_made_the_next() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    let good = offer_of(&bedroom, &game)?;
    for round in 0..2u8 {
        salon.play(&game, &[b'm', round])?;
        bedroom.play(&game, &[b'o', round])?;
        salon.learn_from(&bedroom)?;
        let all = choices(&salon, &game)?;
        let other = all.iter().find(|one| !one.is_here).ok_or("no other")?;
        assert!(
            salon
                .library
                .choose_save(&salon.player, &game, other.revision)?
        );
        bedroom.learn_from(&salon)?;
    }
    let own = salon.key()?.to_string();
    let mut last = offer_of(&salon, &game)?.record;
    for round in 0..14u8 {
        let mut offer = apart(&good, &[round])?;
        offer.record.revision = Revision::from_all([&last.revision])?;
        offer.record.made.console.clone_from(&own);
        last = offer.record.clone();
        give(&salon, &bedroom, offer, &[round])?;
    }
    let kept = history(&salon, &game)?;
    for round in 0..2u8 {
        assert!(kept.contains(&vec![b'm', round]), "{round}");
    }
    Ok(())
}

#[test]
fn a_large_save_that_arrives_pushes_out_no_other() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    for (progress, days_ago) in [(&b"yesterday"[..], 1), (b"today", 0), (b"now", 0)] {
        salon.play(&game, progress)?;
        let save = salon.save_dir(&game);
        let mut record = LocalRecord::read(&save)?.ok_or("no record")?;
        record.save.made.written -= days_ago * 86_400;
        record.write(&save)?;
    }
    let good = offer_of(&bedroom, &game)?;
    let mut last = offer_of(&salon, &game)?.record;
    for content in [vec![0; 101_000_000], b"small".to_vec()] {
        let mut offer = apart(&good, &content)?;
        offer.record.revision = Revision::from_all([&last.revision])?;
        last = offer.record.clone();
        give(&salon, &bedroom, offer, &content)?;
    }
    let kept = history(&salon, &game)?;
    for progress in [&b"yesterday"[..], b"today", b"now"] {
        assert!(kept.iter().any(|save| save == progress), "{progress:?}");
    }
    Ok(())
}

#[test]
fn saves_that_others_replace_before_they_are_used_leave_one_a_day() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    salon.play(&game, b"here")?;
    let before = earlier(&salon, &game)?;
    let good = offer_of(&bedroom, &game)?;
    let mut offer = apart(&good, b"first")?;
    give(&salon, &bedroom, offer.clone(), b"first")?;
    for round in 0..20u8 {
        let revision = Revision::from_all([&offer.record.revision])?;
        offer = apart(&good, &[round])?;
        offer.record.revision = revision;
        offer.record.made.console = format!("{round}");
        give(&salon, &bedroom, offer.clone(), &[round])?;
    }
    assert_eq!(choices(&salon, &game)?.len(), 2);
    assert_eq!(earlier(&salon, &game)?, before + 1);
    assert!(history(&salon, &game)?.contains(&b"first".to_vec()));
    Ok(())
}

#[test]
fn a_console_fills_its_own_share_alone() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    let kitchen = Console::new("Kitchen")?;
    let device = kitchen.device()?;
    salon
        .library
        .change_devices(|list, key| list.add(key, &device))??;
    let good = offer_of(&bedroom, &game)?;
    let (stolen, honest) = (bedroom.key()?, kitchen.key()?);
    let receive = |from, offer| salon.store.receive(from, Offer::Save(offer));

    // States that this version cannot read, and that the player never sees.
    let mut refused = 0;
    for round in 0..20u8 {
        let mut offer = apart(&good, &[round])?;
        offer.record.format = Some("unknown".to_owned());
        refused += usize::from(give(&salon, &bedroom, offer, &[round])? == Reception::NoRoom);
    }
    assert_eq!(refused, 4);
    let reception = give(&salon, &kitchen, apart(&good, b"kitchen")?, b"kitchen")?;
    assert!(matches!(reception, Reception::Missing(_)));
    assert_eq!(choices(&salon, &game)?.len(), 2);

    // Saves of games that do not exist, almost as many as may be.
    for number in 0..15u8 {
        let unknown = GameId::from_digest([number + 100; 32]);
        let place = salon.data().join(format!(
            "home/carried/{}/{unknown}/{number:032x}",
            salon.player
        ));
        fs::create_dir_all(place.join("files"))?;
        fs::File::create(place.join("files/a"))?.set_len(MAX_CARRIED_SAVE)?;
        fs::write(place.join("from"), stolen.to_string())?;
    }
    let of_unknown = |number: u8, content: &[u8]| -> TestResult<SaveOffer> {
        let mut offer = apart(&good, content)?;
        offer.game = GameId::from_digest([number; 32]);
        Ok(offer)
    };
    // Offered together, each has its room.
    let contents = [1u8, 2, 3].map(|byte| (byte, vec![byte; 8 * 1024 * 1024]));
    let mut together = Vec::new();
    for (number, content) in &contents {
        let offer = of_unknown(*number, content)?;
        let item = Item::Save(offer.key());
        let reception = receive(&stolen, offer)?;
        assert!(matches!(reception, Reception::Missing(_)));
        together.push((item, content));
    }
    let mut kept = 0;
    for (item, content) in together {
        let digest = Digest::of(content);
        salon.store.sink(&item, &digest)?.write_all(content)?;
        salon.store.received(&item, &digest)?;
        kept += usize::from(salon.store.commit(&item).is_ok());
    }
    assert_eq!(kept, 2);
    assert_eq!(
        receive(&stolen, of_unknown(4, b"one more")?)?,
        Reception::Refused
    );
    let reception = receive(&honest, of_unknown(4, b"one more")?)?;
    assert!(matches!(reception, Reception::Missing(_)));
    Ok(())
}

#[test]
fn an_offer_that_changes_takes_no_more_than_one() -> TestResult {
    let (salon, bedroom) = home()?;
    let game = import_quest(&salon)?;
    run(&salon, &game, "mine")?;
    exchange(&salon, &bedroom)?;
    let good = offer_of(&salon, &game)?;
    let stolen = bedroom.key()?;
    let incoming = salon.data().join("home/incoming");
    let mut offers = Vec::new();
    for round in 0..6u8 {
        offers.push(apart(&good, &[round])?);
    }
    for size in [1, 3 << 30] {
        for (round, offer) in (0u8..).zip(&offers) {
            let mut again = offer_with(&good, &[("a", file(&[round], size))])?;
            again.record.revision = offer.record.revision.clone();
            salon.store.receive(&stolen, Offer::Save(again))?;
        }
    }
    let on_their_way = fs::read_dir(&incoming)?.count();
    assert!(on_their_way <= 2, "{on_their_way}");

    let first = &offers[0];
    for round in 0..10u8 {
        let mut again = apart(&good, &[round; 1000])?;
        again.record.revision = first.record.revision.clone();
        let item = Item::Save(again.key());
        salon.store.receive(&stolen, Offer::Save(again))?;
        let digest = Digest::of(&[round; 1000]);
        salon
            .store
            .sink(&item, &digest)?
            .write_all(&[round; 1000])?;
        salon.store.received(&item, &digest)?;
    }
    let mut files = 0;
    for save in fs::read_dir(&incoming)? {
        files += fs::read_dir(save?.path().join("files"))?.count();
    }
    assert_eq!(files, 1);
    Ok(())
}

#[test]
fn the_console_that_was_played_on_cannot_erase_what_it_sent_before() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    bedroom.play(&game, b"a hundred hours")?;
    salon.learn_from(&bedroom)?;
    salon.library.waiting_saves(&salon.player, &game)?;
    let good = offer_of(&bedroom, &game)?;
    let mut last = good.record.revision.clone();
    for round in 0..12u8 {
        let mut offer = apart(&good, &[round])?;
        offer.record.revision = Revision::from_all([&last])?;
        last = offer.record.revision.clone();
        give(&salon, &bedroom, offer, &[round])?;
        if round % 3 == 0 {
            // What was there is sent again, to count as the last one of the day.
            let mut again = good.clone();
            again.record.revision = Revision::from_all([&last])?;
            last = again.record.revision.clone();
            salon.take(&bedroom, Offer::Save(again))?;
        }
    }
    let kept = history(&salon, &game)?;
    assert!(kept.contains(&b"a hundred hours".to_vec()));
    assert!(kept.len() <= 3, "{} saves are kept", kept.len());
    Ok(())
}

#[test]
fn a_word_about_a_save_that_waits_does_not_delete_it() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    let kitchen = Console::new("Kitchen")?;
    let device = kitchen.device()?;
    salon
        .library
        .change_devices(|list, key| list.add(key, &device))??;
    salon.play(&game, b"mine")?;
    let mine = offer_of(&salon, &game)?;
    let waits = apart(&mine, b"kitchen")?;
    give(&salon, &kitchen, waits.clone(), b"kitchen")?;
    assert_eq!(choices(&salon, &game)?.len(), 2);

    // The save of the salon, as if it came from the one that waits, or were that one.
    let mut same = mine.clone();
    same.record.revision = waits.record.revision.clone();
    let reception = salon.store.receive(&bedroom.key()?, Offer::Save(same))?;
    assert_eq!(reception, Reception::Refused);
    let mut later = mine;
    later.record.revision = Revision::from_all([&waits.record.revision])?;
    salon.store.receive(&bedroom.key()?, Offer::Save(later))?;
    choices(&salon, &game)?;
    assert!(history(&salon, &game)?.contains(&b"kitchen".to_vec()));
    Ok(())
}

#[test]
fn a_damaged_save_that_waits_blocks_no_other() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    let good = offer_of(&bedroom, &game)?;
    salon.play(&game, b"mine")?;
    let (damaged, chosen) = (apart(&good, b"damaged")?, apart(&good, b"chosen")?);
    give(&salon, &bedroom, damaged.clone(), b"damaged")?;
    give(&salon, &bedroom, chosen.clone(), b"chosen")?;
    let place = salon.data().join(format!(
        "home/waiting/{}/{game}/{}",
        salon.player, damaged.record.revision.id
    ));
    fs::remove_dir_all(place.join("files"))?;
    let chosen = chosen.record.revision.id;
    assert!(salon.library.choose_save(&salon.player, &game, chosen)?);
    let mut newer = apart(&good, b"newer")?;
    let current = revision_of(&salon, &game)?;
    newer.record.revision = Revision::from_all([&current])?;
    give(&salon, &bedroom, newer, b"newer")?;
    assert!(choices(&salon, &game)?.is_empty());
    assert_eq!(fs::read(salon.save_dir(&game).join("a"))?, b"newer");
    Ok(())
}

/// The revision of the save that `console` goes on from.
fn revision_of(console: &Console, game: &GameId) -> TestResult<Revision> {
    let record = LocalRecord::read(&console.save_dir(game))?;
    Ok(record.ok_or("no record")?.save.revision)
}

#[test]
fn a_save_that_cannot_take_its_place_keeps_no_game_from_its_own() -> TestResult {
    let (salon, bedroom) = home()?;
    let game = import_quest(&salon)?;
    import_quest(&bedroom)?;
    run(&salon, &game, "mine")?;
    exchange(&salon, &bedroom)?;
    run(&bedroom, &game, "newer")?;
    // It arrives while the game runs, and a file of it is lost.
    salon.library.begin_session(&salon.player, &game)?;
    salon.learn_from(&bedroom)?;
    let waiting = salon
        .data()
        .join(format!("home/waiting/{}/{game}", salon.player));
    for save in fs::read_dir(&waiting)? {
        fs::remove_dir_all(save?.path().join("files"))?;
    }
    salon.library.end_session(&salon.player, &game, true)?;
    assert!(choices(&salon, &game)?.is_empty());

    let save_dir = salon.save_dir(&game);
    salon.library.begin_session(&salon.player, &game)?;
    let record = LocalRecord::read(&save_dir)?.ok_or("no record")?;
    assert!(record.is_in_use && record.arrived_from.is_none());
    assert_eq!(fs::read(save_dir.join("home/profile.sav"))?, b"mine");
    assert_eq!(fs::read_dir(&waiting)?.count(), 1);
    Ok(())
}

#[test]
fn a_choice_that_was_cut_holds_what_was_not_chosen() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    let good = offer_of(&bedroom, &game)?;
    salon.play(&game, b"mine")?;
    for content in [&b"one"[..], b"two", b"three"] {
        give(&salon, &bedroom, apart(&good, content)?, content)?;
    }
    let aside = tempfile::tempdir()?;
    let waiting = salon.data().join("home/waiting");
    copy(&waiting, aside.path())?;
    let all = choices(&salon, &game)?;
    assert_eq!(all.len(), 4);
    let other = all.iter().find(|one| !one.is_here).ok_or("no other")?;
    let chosen = other.revision;
    assert!(salon.library.choose_save(&salon.player, &game, chosen)?);
    assert!(
        fs::read_dir(waiting.join(format!("{}/{game}", salon.player)))?
            .next()
            .is_none()
    );

    // The cut came before any that was not chosen had left.
    let player = salon.player;
    let salon = salon.after_a_cut(|data| {
        let kept = data.join(format!("history/{player}/{game}"));
        for entry in fs::read_dir(&kept)? {
            let save = entry?.path();
            if save.join("save/a").exists() {
                fs::remove_dir_all(save)?;
            }
        }
        copy(aside.path(), &data.join("home/waiting"))
    })?;
    let count = || -> TestResult<usize> {
        let mut count = 0;
        let kept = salon.data().join(format!("history/{player}/{game}"));
        for entry in fs::read_dir(kept)? {
            let path = entry?.path();
            let is_held = fs::read_to_string(path.join("replaced.json"))?.contains("\"since\":[");
            count += usize::from(is_held && path.join("save/a").exists());
        }
        Ok(count)
    };
    assert_eq!(count()?, 2);
    for session in 0..3u8 {
        salon.play(&game, &[session])?;
    }
    assert_eq!(count()?, 2);
    Ok(())
}

#[test]
fn nobody_else_says_what_a_save_played_here_is() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    salon.play(&game, b"mine")?;
    let mine = offer_of(&salon, &game)?;
    let forged = changed(&mine, |offer| {
        offer["record"]["made"]["console_name"] = json!("Evil");
        offer["record"]["made"]["written"] = json!(4_000_000_000_i64);
        offer["record"]["format"] = json!("poison");
    })?;
    let forged = SaveOffer {
        record: Record {
            revision: Revision::from_all([&mine.record.revision])?,
            ..forged.record
        },
        ..forged
    };
    let reception = salon
        .store
        .receive(&bedroom.key()?, Offer::Save(forged.clone()))?;
    assert_eq!(reception, Reception::AlreadyHere);
    let now = offer_of(&salon, &game)?;
    assert_eq!(now.record.revision.id, forged.record.revision.id);
    assert_eq!(now.record.made, mine.record.made);
    assert_eq!(now.record.format, None);

    // Another content under a revision that is here, or that waits here.
    bedroom.play(&game, b"theirs")?;
    salon.learn_from(&bedroom)?;
    for revision in [&now, &offer_of(&bedroom, &game)?] {
        let mut offer = apart(revision, b"made up")?;
        offer.record.revision = revision.record.revision.clone();
        offer.record.revision.ancestors.clear();
        let key: SaveKey = offer.key();
        let reception = give(&salon, &bedroom, offer, b"made up")?;
        assert_eq!(reception, Reception::Refused, "{key:?}");
    }
    assert_eq!(choices(&salon, &game)?.len(), 2);
    Ok(())
}

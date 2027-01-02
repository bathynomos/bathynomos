//! Which save a game goes on from, what waits for the player, and what is refused.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;

use bathynomos_games::{GameId, SystemId};
use bathynomos_library::{
    Cause, Error, GameTypes, Interrupt, MAX_CARRIED_SAVE, NewSave, Place, SaveVersion,
};
use bathynomos_peer::{Item, Offer, Reception, SaveOffer, Store as _, StoreError};
use bathynomos_save::{Contents, Digest, Entry, Part, Record};
use bathynomos_test_save::kept;
use serde_json::{Value, json};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use crate::console::{Console, TestResult, assert_settled, exchange, home, paired, write_save};
use crate::program::program;

/// A home where both consoles have the same game, and the first has a save of it that both
/// know.
pub fn with_a_save() -> TestResult<(Console, Console, GameId)> {
    let (salon, bedroom) = home()?;
    let game = salon.import_gba(1)?;
    bedroom.import_gba(1)?;
    salon.play(&game, b"start")?;
    exchange(&salon, &bedroom)?;
    bedroom.library.waiting_saves(&bedroom.player, &game)?;
    assert_eq!(bedroom.progress(&game)?.as_deref(), Some(&b"start"[..]));
    Ok((salon, bedroom, game))
}

/// The save that `console` would give of `game`, the only one.
pub fn offer_of(console: &Console, game: &GameId) -> TestResult<SaveOffer> {
    let heads = console.store.saves()?;
    let mut heads = heads.into_iter().filter(|head| head.key.game == *game);
    let head = heads.next().ok_or("no save")?;
    assert!(heads.next().is_none());
    match console.store.offer(&Item::Save(head.key))? {
        Some(Offer::Save(offer)) => Ok(offer),
        _ => Err("no offer".into()),
    }
}

pub fn earlier(console: &Console, game: &GameId) -> TestResult<usize> {
    Ok(console.library.earlier_saves(&console.player, game)?.len())
}

pub fn choices(console: &Console, game: &GameId) -> TestResult<Vec<SaveVersion>> {
    Ok(console
        .library
        .waiting_saves(&console.player, game)?
        .choices)
}

/// Deletes the save as Storage shows it now.
fn delete_everywhere(console: &Console, game: &GameId) -> TestResult<bool> {
    let shown = console.library.saves()?;
    let shown = shown.into_iter().find(|save| save.game == *game);
    let known = shown.map(|save| save.arrived).unwrap_or_default();
    let deleted = console
        .library
        .delete_save_everywhere(&console.player, game, &known)?;
    Ok(deleted)
}

/// The offer after `change` to what is sent of it.
pub fn changed(offer: &SaveOffer, change: impl FnOnce(&mut Value)) -> TestResult<SaveOffer> {
    let mut sent = serde_json::to_value(offer)?;
    change(&mut sent);
    Ok(serde_json::from_value(sent)?)
}

#[test]
fn a_newer_save_takes_the_place_of_the_older_which_goes_to_the_history() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    bedroom.play(&game, b"further")?;
    exchange(&salon, &bedroom)?;
    assert_eq!(salon.progress(&game)?.as_deref(), Some(&b"further"[..]));
    assert!(choices(&salon, &game)?.is_empty());
    assert_eq!(earlier(&salon, &game)?, 1);
    assert_settled(&salon, &bedroom)
}

#[test]
fn a_clock_ten_years_ahead_decides_nothing() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    salon.library.set_wall_clock(|_| 10 * 365 * 86_400);
    salon.play(&game, b"second")?;
    exchange(&salon, &bedroom)?;
    bedroom.play(&game, b"third")?;
    exchange(&salon, &bedroom)?;
    assert_eq!(salon.progress(&game)?.as_deref(), Some(&b"third"[..]));
    Ok(())
}

#[test]
fn saves_that_moved_on_both_sides_wait_until_one_is_chosen() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    salon.play(&game, b"left")?;
    bedroom.play(&game, b"right")?;
    exchange(&salon, &bedroom)?;
    // Each console goes on from its own meanwhile.
    assert_eq!(salon.progress(&game)?.as_deref(), Some(&b"left"[..]));
    assert_eq!(bedroom.progress(&game)?.as_deref(), Some(&b"right"[..]));
    let waiting = choices(&salon, &game)?;
    assert_eq!(waiting.len(), 2);
    assert!(waiting[0].is_here && !waiting[1].is_here);
    assert_eq!(waiting[1].made.console_name, "Bedroom");
    assert_eq!(waiting[1].made.play_time, 7200);
    assert!(waiting[1].size > 0);

    let chosen = waiting[1].revision;
    assert!(salon.library.choose_save(&salon.player, &game, chosen)?);
    assert_eq!(salon.progress(&game)?.as_deref(), Some(&b"right"[..]));
    assert!(choices(&salon, &game)?.is_empty());
    assert!(
        !salon
            .library
            .choose_save(&salon.player, &game, waiting[0].revision)?
    );
    exchange(&salon, &bedroom)?;
    assert!(choices(&bedroom, &game)?.is_empty());
    assert_eq!(bedroom.progress(&game)?.as_deref(), Some(&b"right"[..]));

    // The other one is still there to go back to, everywhere.
    let history = salon.library.earlier_saves(&salon.player, &game)?;
    let left = history
        .iter()
        .find(|save| save.made.console_name == "Salon" && save.made.play_time > 3600)
        .or(history.first())
        .ok_or("nothing in the history")?;
    assert!(
        salon
            .library
            .return_to_save(&salon.player, &game, left.number)?
    );
    assert_eq!(salon.progress(&game)?.as_deref(), Some(&b"left"[..]));
    exchange(&salon, &bedroom)?;
    assert_eq!(bedroom.progress(&game)?.as_deref(), Some(&b"left"[..]));
    assert!(choices(&bedroom, &game)?.is_empty());
    Ok(())
}

#[test]
fn any_number_of_saves_waits_side_by_side() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    let kitchen = Console::new("Kitchen")?;
    let (second, third) = (bedroom.device()?, kitchen.device()?);
    salon
        .library
        .change_devices(|list, key| list.add(key, &third))??;
    let first = salon.device()?;
    kitchen
        .library
        .change_devices(|list, key| list.add(key, &first))??;
    exchange(&salon, &kitchen)?;
    exchange(&salon, &bedroom)?;
    assert!(kitchen.library.device_list()?.device(&second.key).is_some());
    kitchen.library.answer_for_profile(
        &kitchen.player,
        bathynomos_library::ProfileAnswer::SameAs(salon.player),
    )?;
    kitchen.import_gba(1)?;
    exchange(&salon, &kitchen)?;
    exchange(&salon, &bedroom)?;
    for (console, progress) in [(&salon, b"a"), (&bedroom, b"b"), (&kitchen, b"c")] {
        console.library.waiting_saves(&console.player, &game)?;
        console.play(&game, progress)?;
    }
    exchange(&salon, &kitchen)?;
    exchange(&salon, &bedroom)?;
    for console in [&salon, &bedroom] {
        assert_eq!(choices(console, &game)?.len(), 3);
    }
    let chosen = choices(&bedroom, &game)?;
    let chosen = chosen
        .iter()
        .find(|one| one.made.console_name == "Kitchen")
        .ok_or("the save of the kitchen is not here")?;
    assert!(
        bedroom
            .library
            .choose_save(&bedroom.player, &game, chosen.revision)?
    );
    exchange(&salon, &bedroom)?;
    exchange(&salon, &kitchen)?;
    for console in [&salon, &bedroom, &kitchen] {
        assert!(choices(console, &game)?.is_empty());
        assert_eq!(console.progress(&game)?.as_deref(), Some(&b"c"[..]));
    }
    Ok(())
}

#[test]
fn the_same_content_is_the_same_save_whatever_its_clock_shows() -> TestResult {
    let (salon, bedroom) = home()?;
    let game = salon.import_gba(1)?;
    bedroom.import_gba(1)?;
    // As the first release left them: no record says where they come from.
    for (console, clock) in [(&salon, 1), (&bedroom, 2)] {
        let dir = console
            .library
            .create_save_dir(&console.player, &game, None)?
            .ok_or("no such profile")?;
        write_save(&dir, b"same", clock)?;
    }
    exchange(&salon, &bedroom)?;
    for console in [&salon, &bedroom] {
        assert!(choices(console, &game)?.is_empty());
    }
    let records = (offer_of(&salon, &game)?, offer_of(&bedroom, &game)?);
    assert_eq!(records.0.record.revision.id, records.1.record.revision.id);
    // One goes on, and nobody is asked.
    salon.play(&game, b"on")?;
    exchange(&salon, &bedroom)?;
    assert_eq!(bedroom.progress(&game)?.as_deref(), Some(&b"on"[..]));
    Ok(())
}

#[test]
fn saves_of_the_first_release_that_differ_wait_for_the_player() -> TestResult {
    let (salon, bedroom) = home()?;
    let game = salon.import_gba(1)?;
    bedroom.import_gba(1)?;
    for (console, progress) in [(&salon, b"one"), (&bedroom, b"two")] {
        let dir = console
            .library
            .create_save_dir(&console.player, &game, None)?
            .ok_or("no such profile")?;
        write_save(&dir, progress, 0)?;
    }
    exchange(&salon, &bedroom)?;
    assert_eq!(choices(&salon, &game)?.len(), 2);
    assert_eq!(choices(&bedroom, &game)?.len(), 2);
    Ok(())
}

/// What is sent is the files of the save. A game of one system stands for them all, so the
/// rules that the library has for Windows and native games alone are not tested here.
#[test]
fn a_kept_save_of_each_system_reaches_another_console_whole() -> TestResult {
    for system in SystemId::ALL {
        let (salon, bedroom) = home()?;
        let game = salon.import_gba(1)?;
        bedroom.import_gba(1)?;
        let written = salon.save_dir(&game);
        fs::create_dir_all(&written)?;
        kept::restore(system.as_str(), &written)?;
        let contents = |directory: &Path| {
            Contents::read(directory, |path| {
                // What the library writes for itself.
                Ok(match path.starts_with('.') {
                    true => Part::None,
                    false => Part::Whole,
                })
            })
        };
        let expected = contents(&written)?;
        assert!(!expected.files().is_empty(), "{system}");
        if matches!(system, SystemId::Pc | SystemId::Native) {
            let holds = |wanted| expected.entries().any(|(_, entry)| *entry == wanted);
            assert!(holds(Entry::Hidden), "{system}");
            assert!(holds(Entry::Directory { is_opaque: true }), "{system}");
        }

        exchange(&salon, &bedroom)?;
        assert!(choices(&bedroom, &game)?.is_empty(), "{system}");
        assert_eq!(contents(&bedroom.save_dir(&game))?, expected, "{system}");
        assert_eq!(contents(&written)?, expected, "{system}");
    }
    Ok(())
}

#[test]
fn a_save_with_a_damaged_slot_is_left_alone() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    salon.play(&game, b"second")?;
    let slot = ["save.0", "save.1"]
        .map(|slot| salon.save_dir(&game).join(slot))
        .into_iter()
        .find(|slot| slot.exists())
        .ok_or("no slot")?;
    let mut bytes = fs::read(&slot)?;
    *bytes.last_mut().ok_or("empty slot")? ^= 1;
    fs::write(&slot, &bytes)?;
    assert!(salon.store.saves()?.is_empty());
    bedroom.play(&game, b"other")?;
    exchange(&salon, &bedroom)?;
    assert_eq!(fs::read(&slot)?, bytes);
    assert_eq!(bedroom.progress(&game)?.as_deref(), Some(&b"other"[..]));
    // The engine sets the slot aside at the next start; then the saves are compared.
    fs::rename(&slot, slot.with_file_name("save.0.damaged-0"))?;
    // The game started again from what was left, so neither comes from the other.
    assert_eq!(choices(&salon, &game)?.len(), 2);
    assert!(salon.save_dir(&game).join("save.0.damaged-0").exists());
    Ok(())
}

#[test]
fn what_the_engine_set_aside_stays_when_another_save_comes() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    let aside = salon.save_dir(&game).join("save.1.damaged-0");
    fs::write(&aside, b"old")?;
    let store_record = salon.save_dir(&game).join(".store.json");
    fs::write(&store_record, b"{}")?;
    bedroom.play(&game, b"other")?;
    exchange(&salon, &bedroom)?;
    assert_eq!(salon.progress(&game)?.as_deref(), Some(&b"other"[..]));
    assert_eq!(fs::read(aside)?, b"old");
    assert_eq!(fs::read(store_record)?, b"{}");
    assert!(!bedroom.save_dir(&game).join("save.1.damaged-0").exists());
    assert!(!bedroom.save_dir(&game).join(".store.json").exists());
    Ok(())
}

#[test]
fn a_save_that_arrives_while_the_game_is_open_waits_for_its_end() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    let session = salon
        .library
        .begin_session(&salon.player, &game)?
        .ok_or("no such profile")?;
    bedroom.play(&game, b"other")?;
    exchange(&salon, &bedroom)?;
    assert_eq!(salon.progress(&game)?.as_deref(), Some(&b"start"[..]));
    assert!(salon.library.waiting_saves(&salon.player, &game).is_err());
    // Nothing was saved here: the newer one comes.
    salon.library.end_session(&salon.player, &game, true)?;
    assert_eq!(salon.progress(&game)?.as_deref(), Some(&b"other"[..]));
    // Something was: the player chooses.
    salon.library.begin_session(&salon.player, &game)?;
    bedroom.play(&game, b"more")?;
    exchange(&salon, &bedroom)?;
    write_save(&session.save_dir, b"mine", 0)?;
    salon.library.end_session(&salon.player, &game, true)?;
    assert_eq!(salon.progress(&game)?.as_deref(), Some(&b"mine"[..]));
    assert_eq!(choices(&salon, &game)?.len(), 2);
    Ok(())
}

#[test]
fn a_paused_game_gives_its_save_and_a_running_one_does_not() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    let session = salon
        .library
        .begin_session(&salon.player, &game)?
        .ok_or("no such profile")?;
    write_save(&session.save_dir, b"halfway", 0)?;
    assert!(salon.store.saves()?.is_empty());
    salon.library.hold_session(&salon.player, &game)?;
    exchange(&salon, &bedroom)?;
    assert_eq!(bedroom.progress(&game)?.as_deref(), Some(&b"halfway"[..]));
    salon.library.resume_session(&salon.player, &game);
    assert!(salon.store.saves()?.is_empty());
    Ok(())
}

#[test]
fn the_save_of_a_windows_game_that_was_cut_stays_until_a_whole_run() -> TestResult {
    let (salon, bedroom) = home()?;
    let game = salon.import(
        &[
            ("Quest/Quest.exe", &program(0x200)),
            ("Quest/data.bin", b"data"),
        ],
        SystemId::Pc,
    )?;
    let session = salon
        .library
        .begin_session(&salon.player, &game)?
        .ok_or("no such profile")?;
    let file = session.save_dir.join("home/profile.sav");
    fs::create_dir_all(session.save_dir.join("home"))?;
    fs::write(&file, b"half")?;
    salon.library.hold_session(&salon.player, &game)?;
    assert!(salon.store.saves()?.is_empty());
    let salon = salon.restarted(|_| Ok(()))?;
    exchange(&salon, &bedroom)?;
    assert_eq!(bedroom.library.carried_size()?, 0);
    salon.library.begin_session(&salon.player, &game)?;
    fs::write(&file, b"whole")?;
    salon.library.end_session(&salon.player, &game, true)?;
    exchange(&salon, &bedroom)?;
    assert!(bedroom.library.carried_size()? > 0);
    // A crash keeps it here again.
    salon.library.begin_session(&salon.player, &game)?;
    salon.library.end_session(&salon.player, &game, false)?;
    assert!(salon.store.saves()?.is_empty());
    Ok(())
}

#[test]
fn a_save_that_is_deleted_everywhere_goes_everywhere() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    assert!(delete_everywhere(&salon, &game)?);
    assert!(!delete_everywhere(&salon, &game)?);
    assert_eq!(earlier(&salon, &game)?, 0);
    exchange(&salon, &bedroom)?;
    for console in [&salon, &bedroom] {
        assert_eq!(console.progress(&game)?, None);
        assert!(choices(console, &game)?.is_empty());
    }
    assert!(salon.library.saves()?.is_empty());
    // The other console can still bring it back.
    let kept = bedroom.library.earlier_saves(&bedroom.player, &game)?;
    let last = kept.first().ok_or("nothing in the history")?.number;
    assert!(
        bedroom
            .library
            .return_to_save(&bedroom.player, &game, last)?
    );
    exchange(&salon, &bedroom)?;
    assert_eq!(salon.progress(&game)?.as_deref(), Some(&b"start"[..]));
    Ok(())
}

#[test]
fn a_deletion_takes_no_save_that_the_player_did_not_see() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    let shown = salon.library.saves()?.pop().ok_or("no save")?;
    bedroom.play(&game, b"further")?;
    exchange(&salon, &bedroom)?;
    let deleted = salon
        .library
        .delete_save_everywhere(&salon.player, &game, &shown.arrived)?;
    assert!(!deleted);
    assert_eq!(salon.progress(&game)?.as_deref(), Some(&b"further"[..]));
    assert!(delete_everywhere(&salon, &game)?);
    assert_eq!(salon.progress(&game)?, None);
    Ok(())
}

#[test]
fn a_deletion_takes_what_storage_counts() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    assert!(delete_everywhere(&salon, &game)?);
    exchange(&salon, &bedroom)?;
    // The other console has the save in its history alone.
    assert_eq!(bedroom.library.saves()?.len(), 1);
    assert!(delete_everywhere(&bedroom, &game)?);
    assert!(bedroom.library.saves()?.is_empty());

    let dir = bedroom
        .library
        .create_save_dir(&bedroom.player, &game, Some("quest-engine"))?
        .ok_or("no such profile")?;
    fs::write(dir.join("quest.sav"), b"own")?;
    assert_eq!(bedroom.library.saves()?.len(), 1);
    assert!(delete_everywhere(&bedroom, &game)?);
    assert!(bedroom.library.saves()?.is_empty());
    Ok(())
}

#[test]
fn a_save_is_copied_once_its_game_ended() -> TestResult {
    let (salon, _, game) = with_a_save()?;
    let kept = || -> TestResult<usize> {
        let history = salon.data().join("history").join(salon.player.to_string());
        Ok(fs::read_dir(history.join(game.to_string()))?.count())
    };
    salon.play(&game, b"second")?;
    let before = kept()?;
    salon.library.keep_ended(&salon.player, &game)?;
    assert_eq!(kept()?, before + 1);
    // The player has no use for a copy of the save that is there.
    assert_eq!(earlier(&salon, &game)?, before);
    salon.library.begin_session(&salon.player, &game)?;
    assert_eq!(kept()?, before + 1);
    // Nothing is copied of a game that runs.
    write_save(&salon.save_dir(&game), b"third", 0)?;
    salon.library.keep_ended(&salon.player, &game)?;
    assert_eq!(kept()?, before + 1);
    Ok(())
}

#[test]
fn a_deletion_never_takes_a_save_that_went_on_meanwhile() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    delete_everywhere(&salon, &game)?;
    bedroom.play(&game, b"further")?;
    exchange(&salon, &bedroom)?;
    assert_eq!(bedroom.progress(&game)?.as_deref(), Some(&b"further"[..]));
    let waiting = choices(&bedroom, &game)?;
    assert_eq!(waiting.len(), 2);
    assert!(waiting.iter().any(|one| one.is_deletion));
    Ok(())
}

#[test]
fn a_save_of_an_unknown_format_waits_for_a_newer_bathynomos() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    bedroom.play(&game, b"new")?;
    let offer = changed(&offer_of(&bedroom, &game)?, |offer| {
        offer["record"]["format"] = json!("quest-2");
    })?;
    salon.take(&bedroom, Offer::Save(offer))?;
    let waiting = salon.library.waiting_saves(&salon.player, &game)?;
    assert!(waiting.choices.is_empty());
    assert_eq!(waiting.needing_newer_bathynomos.len(), 1);
    assert_eq!(salon.progress(&game)?.as_deref(), Some(&b"start"[..]));
    // It is passed on as it came.
    let heads = salon.store.saves()?;
    assert_eq!(heads.len(), 2);
    let formats: Vec<_> = heads
        .into_iter()
        .filter_map(|head| match salon.store.offer(&Item::Save(head.key)) {
            Ok(Some(Offer::Save(offer))) => offer.record.format,
            _ => None,
        })
        .collect();
    assert_eq!(formats, ["quest-2"]);
    Ok(())
}

#[test]
fn a_save_for_a_game_that_is_not_here_is_carried_until_it_is_played() -> TestResult {
    let (salon, bedroom) = home()?;
    let game = salon.import_gba(1)?;
    salon.play(&game, b"start")?;
    exchange(&salon, &bedroom)?;
    let carried = bedroom.library.carried_size()?;
    assert!(carried > 0);
    assert_eq!(bedroom.progress(&game)?, None);
    // It is given to a third one as well.
    let (given, own) = (offer_of(&bedroom, &game)?, offer_of(&salon, &game)?);
    assert_eq!((given.record, given.contents), (own.record, own.contents));
    assert_eq!(given.player, bedroom.player);

    // A newer one takes its place.
    salon.play(&game, b"further")?;
    exchange(&salon, &bedroom)?;
    assert!(bedroom.library.carried_size()? < 2 * carried);

    bedroom.import_gba(1)?;
    assert!(choices(&bedroom, &game)?.is_empty());
    assert_eq!(bedroom.progress(&game)?.as_deref(), Some(&b"further"[..]));
    assert_eq!(bedroom.library.carried_size()?, 0);
    bedroom.play(&game, b"end")?;
    exchange(&salon, &bedroom)?;
    assert_eq!(salon.progress(&game)?.as_deref(), Some(&b"end"[..]));
    Ok(())
}

#[test]
fn a_large_save_is_not_carried_for_a_game_that_is_not_here() -> TestResult {
    let (salon, bedroom) = home()?;
    let game = salon.import_gba(1)?;
    let large = vec![7; usize::try_from(MAX_CARRIED_SAVE)? + 1];
    salon.play(&game, &large)?;
    exchange(&salon, &bedroom)?;
    assert_eq!(bedroom.library.carried_size()?, 0);
    let refused = bedroom.take(&salon, Offer::Save(offer_of(&salon, &game)?))?;
    assert_eq!(refused, Reception::Refused);
    bedroom.import_gba(1)?;
    exchange(&salon, &bedroom)?;
    bedroom.library.waiting_saves(&bedroom.player, &game)?;
    assert_eq!(bedroom.progress(&game)?, Some(large));
    Ok(())
}

#[test]
fn a_transfer_that_was_cut_goes_on_where_it_stopped() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    bedroom.play(&game, &[9; 5000])?;
    let offer = Offer::Save(offer_of(&bedroom, &game)?);
    let item = offer.item();
    let Reception::Missing(missing) = salon.store.receive(&bedroom.key()?, offer.clone())? else {
        return Err("nothing is missing".into());
    };
    assert_eq!(missing.len(), 1);
    let mut source = bedroom.store.source(&item, &missing[0].digest)?;
    let mut start = std::io::Read::take(&mut source, 1000);
    std::io::copy(
        &mut start,
        &mut salon.store.sink(&item, &missing[0].digest)?,
    )?;
    assert!(matches!(salon.store.commit(&item), Err(StoreError::Gone)));

    let salon = salon.restarted(|_| Ok(()))?;
    let Reception::Missing(missing) = salon.store.receive(&bedroom.key()?, offer.clone())? else {
        return Err("nothing is missing".into());
    };
    assert_eq!(missing[0].held, 1000);
    salon.take(&bedroom, offer)?;
    assert_eq!(salon.progress(&game)?, Some(vec![9; 5000]));
    Ok(())
}

#[test]
fn a_file_that_is_not_the_one_announced_is_deleted() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    bedroom.play(&game, b"other")?;
    let offer = Offer::Save(offer_of(&bedroom, &game)?);
    let item = offer.item();
    let Reception::Missing(missing) = salon.store.receive(&bedroom.key()?, offer)? else {
        return Err("nothing is missing".into());
    };
    let digest = missing[0].digest;
    let length = usize::try_from(missing[0].size)?;
    std::io::Write::write_all(&mut salon.store.sink(&item, &digest)?, &vec![0; length])?;
    assert!(matches!(
        salon.store.received(&item, &digest),
        Err(StoreError::Damaged)
    ));
    assert!(matches!(salon.store.commit(&item), Err(StoreError::Gone)));
    assert!(matches!(
        salon.store.received(&item, &Digest::of(b"never announced")),
        Err(StoreError::Gone)
    ));
    salon.store.abandon(&item)?;
    assert!(matches!(
        salon.store.sink(&item, &digest),
        Err(StoreError::Gone)
    ));
    assert_eq!(salon.progress(&game)?.as_deref(), Some(&b"start"[..]));
    Ok(())
}

/// An offer of `entries`, whose record says of them what is true.
pub fn offer_with(offer: &SaveOffer, entries: &[(&str, Entry)]) -> TestResult<SaveOffer> {
    let entries: BTreeMap<_, _> = entries
        .iter()
        .map(|(path, entry)| ((*path).to_owned(), entry.clone()))
        .collect();
    let contents = Contents::try_from(entries)?;
    let record = Record {
        content: Some(contents.digest()),
        ..offer.record.clone()
    };
    Ok(SaveOffer {
        record,
        contents,
        ..offer.clone()
    })
}

#[test]
fn hostile_offers_are_refused() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    bedroom.play(&game, b"other")?;
    let good = offer_of(&bedroom, &game)?;
    let from = bedroom.key()?;
    let refuses = |offer: SaveOffer| -> TestResult {
        let reception = salon.store.receive(&from, Offer::Save(offer))?;
        assert_eq!(reception, Reception::Refused);
        Ok(())
    };
    // A path that leads out is no save at all.
    for path in ["../out", "/etc/passwd", "a//b", "in/a/file"] {
        let entry =
            json!({"file": {"digest": Digest::of(b"x"), "size": 1, "is_executable": false}});
        assert!(changed(&good, |offer| offer["contents"][path] = entry).is_err());
    }
    let file = |bytes: &[u8], size| Entry::File {
        digest: Digest::of(bytes),
        size,
        is_executable: false,
        meaning: None,
    };
    // Sizes that no storage has, one that says nothing of its bytes, and an empty target.
    let huge = [("a", file(b"a", u64::MAX)), ("b", file(b"b", u64::MAX))];
    refuses(offer_with(&good, &huge)?)?;
    refuses(offer_with(&good, &[("a", file(b"a", 0))])?)?;
    let link = Entry::Link {
        target: String::new(),
    };
    refuses(offer_with(&good, &[("a", link)])?)?;
    // Names that are the library's or the kernel's, and a slot that is no file.
    let directory = || Entry::Directory { is_opaque: false };
    refuses(offer_with(&good, &[(".store.json", file(b"a", 1))])?)?;
    refuses(offer_with(
        &good,
        &[("a", file(b"a", 1)), ("game.work", directory())],
    )?)?;
    refuses(offer_with(
        &good,
        &[("a", file(b"a", 1)), ("save.0", directory())],
    )?)?;
    // A container that hides that it is one.
    refuses(offer_with(&good, &[("save.0", file(b"a", 1))])?)?;
    // A content that is not the one of the record.
    refuses(changed(&good, |offer| {
        offer["record"]["content"] = json!(Digest::of(b"another"));
    })?)?;
    refuses(changed(&good, |offer| {
        offer["title"] = json!("a".repeat(10_000));
    })?)?;
    // A player who is not of the home, and a device that is not.
    refuses(changed(&good, |offer| {
        offer["player"] = json!(bathynomos_games::ProfileId::generate());
    })?)?;
    let stranger = Console::new("Stranger")?.key()?;
    let reception = salon.store.receive(&stranger, Offer::Save(good))?;
    assert_eq!(reception, Reception::Refused);
    Ok(())
}

#[test]
fn a_container_that_says_something_else_than_announced_is_no_save() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    bedroom.play(&game, b"other")?;
    let good = offer_of(&bedroom, &game)?;
    let mut entries: BTreeMap<String, Entry> = good.contents.clone().into();
    for entry in entries.values_mut() {
        if let Entry::File {
            meaning: Some(meaning),
            ..
        } = entry
        {
            meaning.digest = Digest::of(b"something else");
        }
    }
    let contents = Contents::try_from(entries)?;
    let lie = SaveOffer {
        record: Record {
            content: Some(contents.digest()),
            ..good.record.clone()
        },
        contents,
        ..good
    };
    assert!(salon.take(&bedroom, Offer::Save(lie)).is_err());
    assert_eq!(salon.progress(&game)?.as_deref(), Some(&b"start"[..]));
    assert_eq!(salon.store.saves()?.len(), 1);
    Ok(())
}

#[test]
fn a_link_of_a_save_is_never_followed_by_the_library() -> TestResult {
    let (salon, bedroom) = home()?;
    let game = salon.import(
        &[
            ("Quest/Quest.exe", &program(0x200)),
            ("Quest/data.bin", b"data"),
        ],
        SystemId::Pc,
    )?;
    let session = salon
        .library
        .begin_session(&salon.player, &game)?
        .ok_or("no such profile")?;
    let home = session.save_dir.join("home");
    fs::create_dir_all(&home)?;
    let secret = salon.dir.path().join("secret");
    fs::write(&secret, b"secret")?;
    std::os::unix::fs::symlink(&secret, home.join("link"))?;
    fs::write(home.join("profile.sav"), b"one")?;
    salon.library.end_session(&salon.player, &game, true)?;
    exchange(&salon, &bedroom)?;
    let offer = offer_of(&salon, &game)?;
    let item = Item::Save(offer.key());
    let source = salon.store.source(&item, &Digest::of(b"secret"));
    assert!(matches!(source, Err(StoreError::Gone)));
    let there = bedroom.data().join("home/carried");
    let names = walk(&there)?;
    assert!(
        names.iter().all(|name| !name.ends_with("link")),
        "{names:?}"
    );
    // A directory that became a link meanwhile is not entered either.
    let inside = salon.dir.path().join("inside");
    fs::rename(&home, &inside)?;
    std::os::unix::fs::symlink(&inside, &home)?;
    assert!(salon.store.source(&item, &Digest::of(b"one")).is_err());
    Ok(())
}

fn walk(directory: &Path) -> TestResult<Vec<String>> {
    let mut names = Vec::new();
    let mut pending = vec![directory.to_owned()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            names.push(entry.path().display().to_string());
            if entry.file_type()?.is_dir() {
                pending.push(entry.path());
            }
        }
    }
    Ok(names)
}

/// Copies a directory as it is, to put it back as a power cut would have left it.
pub fn copy(from: &Path, to: &Path) -> TestResult {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let to = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy(&entry.path(), &to)?;
        } else {
            fs::copy(entry.path(), to)?;
        }
    }
    Ok(())
}

#[test]
fn a_power_cut_at_any_step_of_an_arrival_loses_no_save() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    let aside = tempfile::tempdir()?;
    salon.library.begin_session(&salon.player, &game)?;
    bedroom.play(&game, b"other")?;
    salon.learn_from(&bedroom)?;
    // It waits, whole, as after a cut before it was put in place.
    let waiting = salon.data().join("home/waiting");
    copy(&waiting, &aside.path().join("waiting"))?;
    copy(&salon.save_dir(&game), &aside.path().join("before"))?;
    let salon = salon.after_a_cut(|_| Ok(()))?;
    assert_eq!(salon.progress(&game)?.as_deref(), Some(&b"other"[..]));
    let count = earlier(&salon, &game)?;
    assert!(count >= 1);

    // It was put in place, and still waits.
    let salon = salon
        .after_a_cut(|data| copy(&aside.path().join("waiting"), &data.join("home/waiting")))?;
    assert_eq!(salon.progress(&game)?.as_deref(), Some(&b"other"[..]));
    assert!(choices(&salon, &game)?.is_empty());
    assert_eq!(earlier(&salon, &game)?, count);

    // The new one was being prepared.
    let player = salon.player;
    let salon = salon.after_a_cut(|data| {
        let arriving = data.join("saves/.arriving");
        copy(
            &aside.path().join("before"),
            &arriving.join(format!("{}.new/{player}-{game}/save", "0".repeat(32))),
        )
    })?;
    assert_eq!(salon.progress(&game)?.as_deref(), Some(&b"other"[..]));
    let left = fs::read_dir(salon.data().join("saves/.arriving"))?.count();
    assert_eq!(left, 0);
    exchange(&salon, &bedroom)?;
    assert_settled(&salon, &bedroom)
}

#[test]
fn the_page_of_the_storage_counts_what_waits_with_its_save() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    let size = |console: &Console| -> TestResult<u64> {
        let saves = console.library.saves()?;
        Ok(saves
            .iter()
            .filter(|save| save.game == game)
            .map(|save| save.size)
            .sum())
    };
    salon.play(&game, b"left")?;
    bedroom.play(&game, b"right")?;
    let alone = size(&salon)?;
    exchange(&salon, &bedroom)?;
    assert!(size(&salon)? > alone);
    assert!(salon.library.remove(&game, |_| {})?);
    assert!(salon.library.delete_save(&salon.player, &game)?);
    assert_eq!(size(&salon)?, 0);
    assert!(choices(&salon, &game)?.is_empty());
    Ok(())
}

#[test]
fn nothing_leaves_without_a_home() -> TestResult {
    let (salon, _) = paired()?;
    let game = salon.import_gba(1)?;
    salon.play(&game, b"one")?;
    assert!(salon.store.saves()?.is_empty());
    Ok(())
}

#[test]
fn the_data_of_an_app_never_leaves() -> TestResult {
    let (salon, bedroom) = home()?;
    let game = salon.import_gba(1)?;
    salon.play(&game, b"signed in")?;
    let salon = salon.restarted(|data| {
        let db = rusqlite::Connection::open(data.join("library/library.sqlite"))?;
        db.execute(
            "INSERT INTO programs (game, kind, origin, revision, touch)
             VALUES (?1, 'app', 'bathynomos', 1, 0)",
            [game.to_string()],
        )?;
        // As it stays once the app is removed.
        db.execute("UPDATE games SET installed = 0", [])?;
        fs::remove_dir_all(data.join("library/games"))?;
        Ok(fs::create_dir(data.join("library/games"))?)
    })?;
    assert!(salon.store.saves()?.is_empty());
    let own = offer_of(&bedroom, &game);
    assert!(own.is_err());
    bedroom.import_gba(1)?;
    bedroom.play(&game, b"theirs")?;
    let theirs = Offer::Save(offer_of(&bedroom, &game)?);
    assert_eq!(salon.take(&bedroom, theirs)?, Reception::Refused);
    exchange(&salon, &bedroom)?;
    assert_eq!(salon.progress(&game)?.as_deref(), Some(&b"signed in"[..]));
    Ok(())
}

#[test]
fn data_whose_game_was_forgotten_stays_where_it_is() -> TestResult {
    let (salon, bedroom) = home()?;
    let game = GameId::from_digest([5; 32]);
    let dir = salon
        .library
        .create_save_dir(&salon.player, &game, None)?
        .ok_or("no such profile")?;
    fs::create_dir(dir.join("home"))?;
    fs::write(dir.join("home/token"), b"secret")?;
    assert!(salon.store.saves()?.is_empty());
    exchange(&salon, &bedroom)?;
    assert_eq!(bedroom.library.carried_size()?, 0);
    Ok(())
}

#[test]
fn what_was_replaced_stays_for_five_sessions() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    salon.play(&game, b"left")?;
    bedroom.play(&game, b"right")?;
    exchange(&salon, &bedroom)?;
    let waiting = choices(&salon, &game)?;
    let right = waiting.iter().find(|one| !one.is_here).ok_or("no other")?;
    salon
        .library
        .choose_save(&salon.player, &game, right.revision)?;
    let is_kept = || -> TestResult<bool> {
        let history = salon.library.earlier_saves(&salon.player, &game)?;
        Ok(history
            .iter()
            .any(|save| save.made.session == waiting[0].made.session))
    };
    for session in 0u8..5 {
        assert!(is_kept()?, "{session}");
        salon.play(&game, &[session])?;
    }
    salon.play(&game, b"end")?;
    assert!(!is_kept()?);
    // The save of the session before, and no more of one day.
    assert!(earlier(&salon, &game)? <= 3);
    Ok(())
}

#[test]
fn a_shell_that_starts_again_puts_nothing_under_a_game_that_runs() -> TestResult {
    let (salon, bedroom, game) = with_a_save()?;
    let session = salon.library.begin_session(&salon.player, &game)?;
    let save_dir = session.ok_or("no such profile")?.save_dir;
    bedroom.play(&game, b"other")?;
    salon.learn_from(&bedroom)?;
    let salon = salon.restarted(|_| Ok(()))?;
    write_save(&save_dir, b"played on", 0)?;
    assert_eq!(salon.progress(&game)?.as_deref(), Some(&b"played on"[..]));
    assert!(matches!(
        salon.library.waiting_saves(&salon.player, &game),
        Err(Error::GameOpen)
    ));
    // Neither its save nor one that waits passes for another: only what waits is given.
    assert_eq!(salon.store.saves()?.len(), 1);

    salon.library.end_session(&salon.player, &game, true)?;
    assert_eq!(salon.progress(&game)?.as_deref(), Some(&b"played on"[..]));
    assert_eq!(choices(&salon, &game)?.len(), 2);

    // One that ended while no shell ran is over for the next one, and so is any after a cut.
    salon.library.begin_session(&salon.player, &game)?;
    let salon = salon.restarted(|_| Ok(()))?;
    assert!(choices(&salon, &game).is_err());
    salon.library.end_other_sessions(&[]);
    assert_eq!(choices(&salon, &game)?.len(), 2);
    salon.library.begin_session(&salon.player, &game)?;
    let salon = salon.after_a_cut(|_| Ok(()))?;
    assert_eq!(choices(&salon, &game)?.len(), 2);
    Ok(())
}

#[test]
fn a_game_starts_and_the_library_opens_whatever_the_home_left() -> TestResult {
    let (salon, _, game) = with_a_save()?;
    let player = salon.player;
    let salon = salon.restarted(|data| {
        fs::create_dir_all(data.join("home/carried"))?;
        fs::write(data.join("home/carried/stray"), b"")?;
        let waiting = data.join(format!("home/waiting/{player}"));
        fs::create_dir_all(&waiting)?;
        let waiting = waiting.join(game.to_string());
        if waiting.is_dir() {
            fs::remove_dir_all(&waiting)?;
        }
        Ok(fs::write(waiting, b"")?)
    })?;
    assert!(salon.library.begin_session(&player, &game)?.is_some());
    assert_eq!(salon.library.carried_size()?, 0);
    Ok(())
}

#[test]
fn a_save_that_a_crash_cut_leaves_the_last_whole_one() -> TestResult {
    let (salon, _) = home()?;
    let game = salon.import(
        &[
            ("Quest/Quest.exe", &program(0x200)),
            ("Quest/data.bin", b"data"),
        ],
        SystemId::Pc,
    )?;
    let run = |text: &str, is_whole| -> TestResult {
        let session = salon.library.begin_session(&salon.player, &game)?;
        let home = session.ok_or("no such profile")?.save_dir.join("home");
        fs::create_dir_all(&home)?;
        fs::write(home.join("profile.sav"), text)?;
        Ok(salon.library.end_session(&salon.player, &game, is_whole)?)
    };
    let kept = || -> TestResult<Vec<String>> {
        let entries = salon.data().join("history").join(salon.player.to_string());
        let mut kept = Vec::new();
        for entry in fs::read_dir(entries.join(game.to_string()))? {
            kept.push(fs::read_to_string(
                entry?.path().join("save/home/profile.sav"),
            )?);
        }
        kept.sort();
        Ok(kept)
    };
    run("whole", true)?;
    run("half", false)?;
    run("later", true)?;
    assert_eq!(kept()?, ["half", "whole"]);
    run("last", true)?;
    assert_eq!(kept()?, ["later"]);
    Ok(())
}

#[test]
fn a_save_that_an_app_replaced_can_be_returned_to() -> TestResult {
    let (salon, _, game) = with_a_save()?;
    write_save(&salon.save_dir(&game), b"never described", 0)?;
    let seen = salon.library.read_save(&salon.player, &game)?;
    let cause = Cause {
        by: "app".to_owned(),
        session: "one".to_owned(),
    };
    let mut prepare = |save: &Path| {
        write_save(save, b"of the app", 0).map_err(|error| io::Error::other(error.to_string()))
    };
    let mut saves = [NewSave {
        game,
        seen,
        is_whole: false,
        prepare: &mut prepare,
    }];
    salon
        .library
        .replace_saves(&salon.player, &cause, &mut saves)?;
    assert_eq!(salon.progress(&game)?.as_deref(), Some(&b"of the app"[..]));
    let last = salon.library.earlier_saves(&salon.player, &game)?;
    let number = last.first().ok_or("nothing was kept")?.number;
    assert!(salon.library.return_to_save(&salon.player, &game, number)?);
    assert_eq!(
        salon.progress(&game)?.as_deref(),
        Some(&b"never described"[..])
    );
    Ok(())
}

/// Installs on `console` a program whose recipe says that `local` stays there.
fn install_with_local(console: &Console, revision: u32, local: &str) -> TestResult<GameId> {
    let drive = console.dir.path().join("drive");
    fs::write(drive.join("quest"), b"program")?;
    let recipe = format!(
        "format = 1\nid = \"example-quest\"\nrevision = {revision}\ntitle = \"Example Quest\"\n\
         version = \"1.0\"\nlicence = \"MIT\"\nsources = \"https://example.org/quest\"\n\
         build = \"official\"\nprocessors = [\"x86_64\", \"aarch64\"]\n\
         exec = [\"{{program}}/quest\"]\ntype = \"game\"\n\
         saves = {{ local = [{local}] }}\n\
         [[download]]\nurl = \"https://example.org/quest\"\nsize = 7\nsha256 = \"{}\"\n\
         kind = \"file\"\nname = \"quest\"\nexecutable = true\n",
        Digest::of(b"program")
    );
    let mut archive = ZipWriter::new(fs::File::create(drive.join("quest.bathynomos-recipe"))?);
    archive.start_file("recipe.toml", SimpleFileOptions::default())?;
    archive.write_all(recipe.as_bytes())?;
    archive.finish()?;
    let interrupt = Interrupt::new();
    let types = GameTypes::known(&[SystemId::Native]);
    let found = console
        .library
        .scan(&[drive], &types, &interrupt, |_| {})?
        .and_then(|mut found| found.recipes.pop())
        .ok_or("no recipe")?;
    let installed = console.library.install_program(
        &found,
        &BTreeMap::new(),
        Place::Console,
        &interrupt,
        |_| {},
    );
    Ok(installed.map_err(|error| format!("{error:?}"))?.id)
}

#[test]
fn what_a_recipe_calls_local_stays_on_each_console() -> TestResult {
    const VIDEO: &str = "home/.config/quest/video.cfg";
    let play = |console: &Console, game: &GameId, progress: &str, video: &str| -> TestResult {
        let session = console.library.begin_session(&console.player, game)?;
        let dir = session.ok_or("no such profile")?.save_dir;
        fs::create_dir_all(dir.join("home/.config/quest"))?;
        fs::write(dir.join("home/quest.sav"), progress)?;
        fs::write(dir.join(VIDEO), video)?;
        Ok(console.library.end_session(&console.player, game, true)?)
    };
    let found = |console: &Console, game: &GameId| -> TestResult<(String, String)> {
        let dir = console.save_dir(game);
        Ok((
            fs::read_to_string(dir.join("home/quest.sav"))?,
            fs::read_to_string(dir.join(VIDEO))?,
        ))
    };
    let (salon, bedroom) = home()?;
    let game = install_with_local(&salon, 1, &format!("\"{VIDEO}\""))?;
    assert_eq!(
        install_with_local(&bedroom, 1, &format!("\"{VIDEO}\""))?,
        game
    );

    play(&salon, &game, "one", "1080p")?;
    exchange(&salon, &bedroom)?;
    bedroom.library.waiting_saves(&bedroom.player, &game)?;
    assert!(!bedroom.save_dir(&game).join(VIDEO).exists());
    play(&bedroom, &game, "two", "720p")?;
    exchange(&salon, &bedroom)?;
    assert_eq!(found(&salon, &game)?, ("two".into(), "1080p".into()));
    assert_eq!(found(&bedroom, &game)?, ("two".into(), "720p".into()));
    assert_settled(&salon, &bedroom)?;

    // Other settings alone are no other save.
    play(&salon, &game, "two", "480p")?;
    exchange(&salon, &bedroom)?;
    assert_eq!(found(&bedroom, &game)?, ("two".into(), "720p".into()));
    assert!(choices(&bedroom, &game)?.is_empty());
    assert_settled(&salon, &bedroom)
}

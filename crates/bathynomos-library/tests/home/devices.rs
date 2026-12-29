//! What a console is to the others.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::time::{Duration, SystemTime};

use bathynomos_library::FriendConsole;
use bathynomos_peer::Store as _;

use crate::console::{Console, TestResult, exchange, home, paired};

#[test]
fn the_keys_are_made_once_and_only_the_user_reads_them() -> TestResult {
    let console = Console::new("Salon")?;
    let (key, transport) = (console.key()?, console.library.home_transport()?.public());
    assert_ne!(key, transport);
    let file = console.data().join("home/device.json");
    assert_eq!(fs::metadata(&file)?.permissions().mode() & 0o777, 0o600);
    let console = console.restarted(|_| Ok(()))?;
    assert_eq!(console.key()?, key);
    assert_eq!(console.library.home_transport()?.public(), transport);
    assert_eq!(console.library.device_name()?, "Salon");
    assert!(!console.library.set_device_name(" \u{202e}")?);
    Ok(())
}

#[test]
fn a_damaged_file_of_keys_makes_a_new_console_and_is_kept_aside() -> TestResult {
    let console = Console::new("Salon")?;
    let key = console.key()?;
    let console = console.restarted(|data| Ok(fs::write(data.join("home/device.json"), "{")?))?;
    assert_ne!(console.key()?, key);
    assert!(console.data().join("home/device.json.damaged").exists());
    Ok(())
}

#[test]
fn the_devices_of_the_home_are_listed_with_when_they_answered() -> TestResult {
    let (salon, bedroom) = paired()?;
    let seen = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
    salon.library.saw_device(&bedroom.key()?, seen)?;
    let salon = salon.restarted(|_| Ok(()))?;
    let devices = salon.library.home_devices()?;
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].device.name, "Bedroom");
    assert_eq!(devices[0].last_seen, Some(seen));
    assert!(!devices[0].is_undecided);
    assert_eq!(devices[0].depends_on, []);
    Ok(())
}

#[test]
fn a_console_has_one_name_in_its_home() -> TestResult {
    let (salon, bedroom) = paired()?;
    bedroom.learn_from(&salon)?;
    assert!(bedroom.library.set_device_name("Attic")?);
    exchange(&salon, &bedroom)?;
    assert_eq!(salon.library.home_devices()?[0].device.name, "Attic");
    let key = bedroom.key()?;
    salon
        .library
        .change_devices(|list, own| list.rename(own, &key, "Cellar".to_owned()))??;
    exchange(&salon, &bedroom)?;
    let bedroom = bedroom.restarted(|_| Ok(()))?;
    assert_eq!(bedroom.library.device_name()?, "Cellar");
    Ok(())
}

#[test]
fn a_removal_is_shown_until_every_other_device_was_told() -> TestResult {
    let (salon, bedroom) = paired()?;
    let attic = Console::new("Attic")?;
    let device = attic.device()?;
    salon
        .library
        .change_devices(|list, key| list.add(key, &device))??;
    salon
        .library
        .change_devices(|list, key| list.remove(key, &device.key))??;
    let salon = salon.restarted(|_| Ok(()))?;
    let removed = salon.library.removed_devices()?;
    assert_eq!(removed.len(), 1);
    assert_eq!(removed[0].name, "Attic");
    let accepted_by: Vec<_> = (removed[0].accepted_by.iter())
        .map(|device| device.key)
        .collect();
    assert_eq!(accepted_by, [bedroom.key()?]);
    let salon = salon.restarted(|_| Ok(()))?;
    salon
        .library
        .saw_device(&bedroom.key()?, SystemTime::now())?;
    assert_eq!(salon.library.removed_devices()?.len(), 1, "it may not know");
    salon.library.told_device(&bedroom.key()?)?;
    assert!(salon.library.removed_devices()?.is_empty());
    Ok(())
}

#[test]
fn a_console_that_leaves_forgets_the_home_and_keeps_what_was_played() -> TestResult {
    let (salon, bedroom) = home()?;
    let (here, there) = (salon.import_gba(1)?, bedroom.import_gba(2)?);
    salon.play(&here, b"mine")?;
    bedroom.play(&there, b"theirs")?;
    bedroom.library.list_games(&|| false)?;
    exchange(&salon, &bedroom)?;
    assert!(salon.library.carried_size()? > 0);
    assert_eq!(salon.library.games_elsewhere(&|_| true)?.len(), 1);

    let key = salon.key()?;
    salon.library.leave_home()?;
    assert_ne!(salon.key()?, key);
    assert_eq!(salon.library.device_name()?, "Salon");
    assert!(salon.library.home_devices()?.is_empty());
    assert!(salon.library.games_elsewhere(&|_| true)?.is_empty());
    assert_eq!(salon.library.carried_size()?, 0);
    assert!(salon.store.players()?.is_empty());
    assert_eq!(salon.progress(&here)?.as_deref(), Some(&b"mine"[..]));
    // What was played here under the old key still counts, once.
    let play = salon.library.history(&salon.player)?;
    assert_eq!(play[&here].play_time, Duration::from_secs(3600));
    Ok(())
}

#[test]
fn a_power_cut_while_leaving_ends_with_the_home_forgotten() -> TestResult {
    let (salon, bedroom) = home()?;
    bedroom.import_gba(2)?;
    bedroom.library.list_games(&|| false)?;
    salon.learn_from(&bedroom)?;
    let salon = salon.restarted(|data| {
        let path = data.join("home/device.json");
        let mut stored: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
        stored["is_forgetting"] = true.into();
        Ok(fs::write(path, stored.to_string())?)
    })?;
    assert!(salon.library.games_elsewhere(&|_| true)?.is_empty());
    assert!(salon.store.players()?.is_empty());
    let text = fs::read_to_string(salon.data().join("home/device.json"))?;
    assert!(text.contains("\"is_forgetting\":false"));
    Ok(())
}

#[test]
fn a_removed_device_takes_its_games_with_it() -> TestResult {
    let (salon, bedroom) = home()?;
    bedroom.import_gba(2)?;
    bedroom.library.list_games(&|| false)?;
    salon.learn_from(&bedroom)?;
    assert_eq!(salon.library.games_elsewhere(&|_| true)?.len(), 1);
    let removed = bedroom.key()?;
    salon
        .library
        .change_devices(|list, key| list.remove(key, &removed))??;
    assert!(salon.library.games_elsewhere(&|_| true)?.is_empty());
    assert!(!salon.store.overview()?.games.contains_key(&removed));
    Ok(())
}

#[test]
fn a_friend_is_remembered_apart_from_the_home() -> TestResult {
    let (console, other) = (Console::new("Salon")?, Console::new("Other")?);
    let device = other.device()?;
    let friend = FriendConsole {
        key: device.key,
        transport: device.transport,
        name: device.name,
        seen: None,
    };
    assert!(console.library.add_friend(&friend)?);
    assert!(console.library.add_friend(&friend)?);
    let own = FriendConsole {
        key: console.key()?,
        ..friend.clone()
    };
    assert!(!console.library.add_friend(&own)?);
    let console = console.restarted(|_| Ok(()))?;
    assert_eq!(console.library.friends()?, std::slice::from_ref(&friend));
    let seen = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
    console.library.saw_device(&device.key, seen)?;
    assert_eq!(console.library.friends()?[0].last_seen(), Some(seen));
    assert!(console.library.home_devices()?.is_empty());
    assert!(console.library.remove_friend(&device.key)?);
    assert!(!console.library.remove_friend(&device.key)?);

    // One that joins the home is no friend's.
    assert!(console.library.add_friend(&friend)?);
    let game = console.import_gba(1)?;
    let given = console.listed(&game)?;
    console.library.give_game(&device.key, &given)?;
    let joining = other.device()?;
    console
        .library
        .change_devices(|list, own| list.add(own, &joining))??;
    assert!(console.library.friends()?.is_empty());
    assert!(console.library.given_games()?.is_empty());
    assert!(!console.library.add_friend(&friend)?);
    Ok(())
}

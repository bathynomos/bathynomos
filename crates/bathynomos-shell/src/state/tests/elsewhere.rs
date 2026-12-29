//! "All my games": what the other devices of a home have.

use super::my_devices::{DECK, SERVER, home as shared};
use super::*;
use crate::home_devices::{
    Command, DeviceId, ElsewhereGame, ElsewherePlay, ElsewhereVersion, HomeTransfer,
    HomeTransferFailure, HomeTransferState, News, Report, Runs, Seen, VersionId,
};
use crate::settings::LibrarySort;
use crate::state::add::{AddRow, Listed};
use crate::state::elsewhere::{
    ElsewhereAccept, ElsewhereRow, ElsewhereSort, ElsewhereStanding, ElsewhereTab, ROW_GAMES,
};
use crate::state::settings::Place;
use crate::state::{DevicesPlace, SortingRow, TextSubject};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn day(day: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(day * 86_400)
}

fn id(number: usize) -> Result<GameId, InvalidGameId> {
    format!("{:064x}", number + 1000).parse()
}

/// The game of a title that starts with the letter of its number, on the handheld.
fn title(number: usize) -> Result<ElsewhereGame, InvalidGameId> {
    let letter = char::from(b'A' + u8::try_from(number % 26).unwrap_or_default());
    Ok(ElsewhereGame {
        id: id(number)?,
        title: format!("{letter} game {number:03}"),
        system: Some(SystemId::Gba),
        runs: Runs::Yes,
        cover: None,
        versions: vec![version(number, DECK)],
        plays: Vec::new(),
    })
}

fn version(number: usize, on: DeviceId) -> ElsewhereVersion {
    ElsewhereVersion {
        id: VersionId([u8::try_from(number % 256).unwrap_or_default(); 32]),
        size: 1_000_000,
        added: day(u64::try_from(number).unwrap_or_default()),
        devices: vec![on],
    }
}

impl Console {
    fn told(&mut self, report: Report) -> Vec<Effect> {
        self.input(Input::HomeDevices(report))
    }

    /// On the page, with these games.
    fn with_elsewhere(games: Vec<ElsewhereGame>) -> Result<Self, Box<dyn std::error::Error>> {
        let mut console = Self::new(1)?;
        console.input(Input::LibraryGrid {
            columns: 5,
            rows: 3,
        });
        console.input(Input::PlatformOrder(vec![SystemId::Nds, SystemId::Gba]));
        console.told(Report::Home(Box::new(shared())));
        console.told(Report::Elsewhere(games.into()));
        console.shell.open_add();
        while console.shell.add_focus() != Some(AddRow::AllMyGames) {
            console.press(Action::Down);
        }
        console.settle();
        console.press(Action::Accept);
        console.settle();
        assert!(console.shell.elsewhere_is_shown());
        Ok(console)
    }

    fn played(&self, days: u64) -> Option<ElsewherePlay> {
        Some(ElsewherePlay {
            player: self.shell.profiles().current()?,
            last: day(days),
            time: Duration::from_secs(60 * days),
            console: "Handheld".to_owned(),
        })
    }

    fn elsewhere_title(&self) -> Option<&str> {
        Some(&self.shell.elsewhere_game()?.title)
    }

    fn handheld_seen(&mut self, seen: Seen) {
        let mut home = shared();
        home.devices[0].seen = seen;
        self.told(Report::Home(Box::new(home)));
    }

    fn sorting_on(&mut self, row: SortingRow) {
        for _ in self.shell.sorting_rows() {
            self.press(Action::Up);
        }
        while self.shell.sorting() != Some(row) {
            let before = self.shell.sorting();
            self.press(Action::Down);
            assert_ne!(self.shell.sorting(), before, "{row:?} is not in the panel");
        }
        self.settle();
    }
}

fn some(count: usize) -> Result<Vec<ElsewhereGame>, InvalidGameId> {
    (0..count).map(title).collect()
}

#[test]
fn the_row_shows_once_something_keeps_the_devices() -> TestResult {
    let mut console = Console::new(1)?;
    let port = Wired {
        enabled: true,
        link: WiredLink::Unplugged,
    };
    console.network_event(wireless::Event::State(Some(State {
        wifi: None,
        wired: Some(port),
    })));
    assert!(!console.shell.add_rows().contains(&AddRow::AllMyGames));
    console.told(Report::Home(Box::default()));
    console.shell.open_add();
    console.press(Action::Down);
    assert_eq!(console.shell.add_focus(), Some(AddRow::AllMyGames));
    console.settle();
    console.press(Action::Accept);
    assert!(console.shell.shares_with_none());
    console.settle();
    console.press(Action::Accept);
    let place = console.shell.settings_screen().place();
    assert!(
        matches!(place, Place::MyDevices(DevicesPlace::List(_))),
        "{place:?}"
    );
    Ok(())
}

#[test]
fn the_rows_put_forward_what_the_player_started_then_the_rest() -> TestResult {
    let mut console = Console::with_elsewhere(some(30)?)?;
    let mut games = some(30)?;
    games[3].plays.extend(console.played(2));
    games[7].plays.extend(console.played(5));
    console.told(Report::Elsewhere(games.into()));
    let rows = console.shell.elsewhere_rows();
    let kinds: Vec<_> = rows.iter().map(|(row, _)| *row).collect();
    assert_eq!(
        kinds,
        [
            ElsewhereRow::Continue,
            ElsewhereRow::NeverPlayed,
            ElsewhereRow::RecentlyAdded
        ]
    );
    let titles = |row: usize| -> Vec<_> {
        let games = console.shell.elsewhere_games();
        rows[row].1.iter().map(|&at| games[at].id).collect()
    };
    assert_eq!(titles(0), [id(7)?, id(3)?], "the last played first");
    assert_eq!(titles(1).len(), ROW_GAMES);
    assert_eq!(titles(2)[..2], [id(29)?, id(28)?], "the last added first");
    assert_eq!(
        console.shell.elsewhere_row_total(ElsewhereRow::NeverPlayed),
        28
    );
    Ok(())
}

#[test]
fn a_row_keeps_the_tile_that_it_was_left_on_and_ends_with_all_of_them() -> TestResult {
    let mut console = Console::with_elsewhere(some(40)?)?;
    assert_eq!(
        console.shell.elsewhere_row(),
        Some(ElsewhereRow::NeverPlayed)
    );
    console.presses(Action::Right, 2);
    let left = console.elsewhere_title().map(str::to_owned);
    console.press(Action::Down);
    assert_eq!(
        console.shell.elsewhere_row(),
        Some(ElsewhereRow::RecentlyAdded)
    );
    assert_eq!(console.shell.elsewhere_focus(), Some(0));
    console.press(Action::Up);
    assert_eq!(console.elsewhere_title(), left.as_deref());
    console.presses(Action::Right, ROW_GAMES);
    assert_eq!(console.shell.elsewhere_game(), None);
    console.settle();
    console.press(Action::Accept);
    assert_eq!(console.shell.elsewhere_tab(), ElsewhereTab::All);
    assert!(console.shell.elsewhere_is_filtered(), "those never played");
    assert_eq!(console.shell.elsewhere_grid().len(), 40);
    Ok(())
}

#[test]
fn a_game_is_asked_for_once_then_shown_in_the_transfers() -> TestResult {
    let mut console = Console::with_elsewhere(some(3)?)?;
    let game = console.shell.elsewhere_game().ok_or("no game")?.clone();
    let version = game.versions[0].id;
    let fetch = Effect::HomeDevices(Command::Fetch(game.id, version));
    assert_eq!(console.press(Action::Accept), std::slice::from_ref(&fetch));
    console.settle();
    assert_eq!(console.press(Action::Accept), [], "it was asked for");
    let transfer = HomeTransfer {
        game: game.id,
        version,
        title: game.title.clone(),
        cover: None,
        size: 10,
        received: 4,
        from: "Handheld".to_owned(),
        state: HomeTransferState::Copying,
    };
    console.told(Report::Transfers(vec![transfer.clone()]));
    console.settle();
    console.press(Action::Accept);
    assert_eq!(
        console.shell.listed_focus(),
        Some(Listed::FromHome(game.id))
    );
    let failed = HomeTransfer {
        state: HomeTransferState::Failed(HomeTransferFailure::NoRoom),
        ..transfer.clone()
    };
    console.told(Report::Transfers(vec![failed]));
    let entry = Listed::FromHome(game.id);
    let first = console.shell.main_action(entry);
    assert_eq!(first, Some(TransferAction::FreeSpace));
    let failed = HomeTransfer {
        state: HomeTransferState::Failed(HomeTransferFailure::Failed),
        ..transfer
    };
    console.told(Report::Transfers(vec![failed]));
    console.settle();
    assert_eq!(console.press(Action::Accept), [fetch], "tried again");
    console.press(Action::Option);
    console.settle();
    assert_eq!(console.press(Action::Accept), [], "a part of it came");
    console.press(Action::Right);
    console.settle();
    let stop = Effect::HomeDevices(Command::StopFetching(game.id, version));
    assert_eq!(console.press(Action::Accept), [stop]);
    assert!(console.shell.home_transfers().is_empty());
    console.settle();
    console.press(Action::Back);
    assert!(console.shell.elsewhere_is_shown());
    Ok(())
}

#[test]
fn a_game_of_a_device_that_is_off_waits_for_it() -> TestResult {
    let mut console = Console::with_elsewhere(some(3)?)?;
    let standing = |console: &Console| match console.shell.accepts() {
        super::super::Accepts::Elsewhere(ElsewhereAccept::Game(_, standing)) => Some(standing),
        _ => None,
    };
    assert_eq!(standing(&console), Some(ElsewhereStanding::Available));
    console.handheld_seen(Seen::At(day(1)));
    assert_eq!(standing(&console), Some(ElsewhereStanding::Off));
    console.presses(Action::R1, 2);
    assert_eq!(console.shell.elsewhere_tab(), ElsewhereTab::Available);
    assert_eq!(console.shell.elsewhere_grid().len(), 0);
    console.handheld_seen(Seen::Now);
    assert_eq!(console.shell.elsewhere_grid().len(), 3);
    Ok(())
}

#[test]
fn a_game_that_cannot_run_here_is_not_brought() -> TestResult {
    for runs in [Runs::No, Runs::WithNewerBathynomos] {
        let mut games = some(1)?;
        games[0].runs = runs;
        let mut console = Console::with_elsewhere(games)?;
        assert_eq!(console.press(Action::Accept), []);
        assert!(console.shell.elsewhere_details_open(), "they tell why");
        assert_eq!(console.shell.elsewhere_version(), None);
        console.settle();
        assert_eq!(console.press(Action::Accept), []);
    }
    Ok(())
}

#[test]
fn a_game_with_several_versions_lets_the_player_pick() -> TestResult {
    let mut games = some(1)?;
    games[0].versions.push(version(9, SERVER));
    let mut console = Console::with_elsewhere(games)?;
    assert_eq!(console.press(Action::Accept), []);
    assert_eq!(console.shell.elsewhere_version(), Some(0));
    console.press(Action::Back);
    assert_eq!(console.shell.elsewhere_version(), None);
    assert!(console.shell.elsewhere_is_shown());
    console.settle();
    console.press(Action::Accept);
    console.press(Action::Down);
    console.settle();
    let fetch = Command::Fetch(id(0)?, version(9, SERVER).id);
    assert_eq!(console.press(Action::Accept), [Effect::HomeDevices(fetch)]);
    assert_eq!(console.shell.elsewhere_version(), None);
    Ok(())
}

#[test]
fn the_grid_is_sorted_filtered_and_searched() -> TestResult {
    let mut games = some(30)?;
    games[1].versions = vec![version(1, SERVER)];
    games[2].system = Some(SystemId::Nds);
    let mut console = Console::with_elsewhere(games)?;
    console.press(Action::R1);
    assert_eq!(console.elsewhere_title(), Some("A game 000"));
    console.press(Action::Action);
    assert_eq!(console.shell.sorting(), Some(SortingRow::Search));
    console.sorting_on(SortingRow::SortElsewhere(ElsewhereSort::Added));
    console.press(Action::Accept);
    let first = console.shell.elsewhere_grid()[0];
    assert_eq!(console.shell.elsewhere_games()[first].id, id(29)?);
    assert_eq!(
        console.elsewhere_title(),
        Some("A game 000"),
        "the focus stays on its game"
    );
    console.sorting_on(SortingRow::Device(Some(SERVER)));
    console.press(Action::Accept);
    assert_eq!(console.shell.elsewhere_grid().len(), 1);
    assert_eq!(console.elsewhere_title(), Some("B game 001"));
    console.sorting_on(SortingRow::Reset);
    console.press(Action::Accept);
    assert!(!console.shell.elsewhere_is_filtered());
    let by_name = ElsewhereSort::Library(LibrarySort::Name);
    assert_eq!(console.shell.elsewhere_sort(), Some(by_name));
    console.sorting_on(SortingRow::Platform(Some(SystemId::Nds)));
    console.press(Action::Accept);
    assert_eq!(console.shell.elsewhere_grid().len(), 1);
    console.sorting_on(SortingRow::Platform(None));
    console.press(Action::Accept);
    console.sorting_on(SortingRow::Search);
    console.press(Action::Accept);
    assert_eq!(console.text_subject(), Some(TextSubject::GameSearch));
    for letter in "à GAME 0".chars() {
        console.typing(text_entry::Input::Typed(letter));
    }
    console.typing(text_entry::Input::Done);
    assert_eq!(
        console.shell.elsewhere_grid().len(),
        2,
        "without its accent"
    );
    console.press(Action::Action);
    assert_eq!(console.shell.sorting(), None);
    Ok(())
}

#[test]
fn l2_and_r2_go_from_letter_to_letter() -> TestResult {
    let mut console = Console::with_elsewhere(some(60)?)?;
    assert_eq!(console.press(Action::R2), [], "only in a grid");
    console.press(Action::R1);
    assert_eq!(
        console.press(Action::R2),
        [Effect::ShowLetter("B".to_owned())]
    );
    assert_eq!(console.elsewhere_title(), Some("B game 001"));
    Ok(())
}

#[test]
fn the_page_of_a_game_does_what_its_tile_does() -> TestResult {
    let mut console = Console::with_elsewhere(some(2)?)?;
    let game = console.shell.elsewhere_game().ok_or("no game")?.clone();
    console.press(Action::Option);
    assert!(console.shell.elsewhere_details_open());
    console.settle();
    let fetch = Command::Fetch(game.id, game.versions[0].id);
    assert_eq!(console.press(Action::Accept), [Effect::HomeDevices(fetch)]);
    assert!(console.shell.elsewhere_details_open());
    console.press(Action::Back);
    assert!(!console.shell.elsewhere_details_open());
    assert!(console.shell.elsewhere_is_shown());
    Ok(())
}

#[test]
fn a_game_that_came_joins_the_library() -> TestResult {
    let mut console = Console::with_elsewhere(some(2)?)?;
    let before = console.shell.library().len();
    let mut game = game(before)?;
    game.title = "A game 000".to_owned();
    console.told(Report::Arrived(Box::new(game)));
    assert_eq!(console.shell.library().len(), before + 1);
    let told = NoticeKind::TransferAdded("A game 000".to_owned());
    assert!(console.notices().iter().any(|(notice, _)| *notice == told));
    Ok(())
}

#[test]
fn what_is_open_over_a_game_closes_with_it() -> TestResult {
    let mut console = Console::with_elsewhere(some(3)?)?;
    console.press(Action::Option);
    let opened = console.shell.elsewhere_game().ok_or("no game")?.id;
    // One that sorts earlier leaves the page on its game.
    let mut games = some(3)?;
    let mut earlier = some(4)?.remove(3);
    earlier.title = "A".to_owned();
    games.push(earlier);
    console.told(Report::Elsewhere(games.clone().into()));
    assert!(console.shell.elsewhere_details_open());
    let shown = console.shell.elsewhere_game().map(|game| game.id);
    assert_eq!(shown, Some(opened));
    games.retain(|game| game.id != opened);
    console.told(Report::Elsewhere(games.into()));
    assert!(!console.shell.elsewhere_details_open());
    assert!(console.shell.elsewhere_game().is_some());
    Ok(())
}

#[test]
fn the_version_to_pick_stays_the_same_one() -> TestResult {
    let mut games = some(1)?;
    games[0].versions.push(version(9, SERVER));
    let mut console = Console::with_elsewhere(games.clone())?;
    console.press(Action::Accept);
    console.press(Action::Down);
    games[0].versions.insert(0, version(5, SERVER));
    console.told(Report::Elsewhere(games.clone().into()));
    assert_eq!(console.shell.elsewhere_version(), Some(2));
    games[0].versions.pop();
    console.told(Report::Elsewhere(games.into()));
    assert_eq!(console.shell.elsewhere_version(), None);
    assert!(console.shell.elsewhere_is_shown());
    Ok(())
}

#[test]
fn a_game_that_was_refused_can_be_asked_for_again() -> TestResult {
    let mut console = Console::with_elsewhere(some(1)?)?;
    let asked = console.press(Action::Accept);
    assert_eq!(asked.len(), 1);
    console.settle();
    console.told(Report::News(News::NotChanged));
    console.settle();
    assert_eq!(console.press(Action::Accept), asked);
    Ok(())
}

#[test]
fn the_focus_stays_on_its_game_and_leaves_one_that_came() -> TestResult {
    let mut console = Console::with_elsewhere(some(4)?)?;
    console.press(Action::R1);
    console.presses(Action::Right, 2);
    let mut games = some(4)?;
    games.remove(0);
    console.told(Report::Elsewhere(games.clone().into()));
    assert_eq!(console.elsewhere_title(), Some("C game 002"));
    games.remove(1);
    console.told(Report::Elsewhere(games.into()));
    assert_eq!(console.elsewhere_title(), Some("D game 003"));
    console.told(Report::Elsewhere(Vec::new().into()));
    assert_eq!(console.shell.elsewhere_focus(), None);
    assert!(console.shell.elsewhere_is_shown());
    Ok(())
}

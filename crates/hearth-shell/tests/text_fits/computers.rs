//! The scenes of the games of a computer (`docs/design/content.md`, "Games of a
//! computer").

use std::time::Instant;

use hearth_games::{ComputerExit, Exit};
use hearth_shell::computers::{
    ComputerFailure, Event, FoundComputer, OfferedGame, PairingFailure, StartFailure, StartStep,
};
use hearth_shell::settings::UiScale;
use hearth_shell::state::{Action, Battery, Charge, Input, Warning};
use hearth_shell::updates;

use crate::console::{COMPUTER, Console, GAME, OTHER_GAME, computer};
use crate::{Check, Result, VERSION};

pub fn scenes(check: &mut Check, scale: UiScale) -> Result<()> {
    adding(check, scale)?;
    pairing(check, scale)?;
    page(check, scale)?;
    choosing(check, scale)?;
    titles(check, scale)?;
    starts(check, scale)?;
    power(check, scale)?;
    notices(check, scale)
}

fn found(name: &str, last: u8) -> FoundComputer {
    FoundComputer {
        name: name.to_owned(),
        address: ([192, 168, 1, last], 47989).into(),
        paired: None,
    }
}

/// The page "Add", on the computer that is paired.
fn on_add(scale: UiScale) -> Result<Console> {
    let mut console = Console::with_computer(1, scale)?;
    console.presses(&[Action::Down, Action::Accept, Action::Down]);
    Ok(console)
}

fn searching(scale: UiScale) -> Result<Console> {
    let mut console = on_add(scale)?;
    console.presses(&[Action::Down, Action::Accept]);
    Ok(console)
}

fn adding(check: &mut Check, scale: UiScale) -> Result<()> {
    let mut console = on_add(scale)?;
    check.home(&mut console, "AddView", "adding, on a computer");
    console.press(Action::Down);
    check.home(&mut console, "AddView", "adding, on another computer");

    let mut console = searching(scale)?;
    check.home(&mut console, "ComputerSearch", "searching for computers");
    console.computers(Event::Found(Vec::new()));
    check.home(&mut console, "ComputerSearch", "no computer found");
    let paired = computer()?;
    console.computers(Event::Found(vec![
        FoundComputer {
            name: paired.name,
            address: paired.address,
            paired: Some(paired.id),
        },
        found("Attic", 30),
        found("Desk", 31),
    ]));
    check.home(&mut console, "ComputerSearch", "computers found");
    console.presses(&[Action::Down; 3]);
    check.home(
        &mut console,
        "ComputerSearch",
        "computers found, on the help",
    );
    console.press(Action::Accept);
    check.home(&mut console, "ComputerHelp", "preparing a computer");
    console.presses(&[Action::Back, Action::Down, Action::Accept]);
    check.home(&mut console, "Keyboard", "the address of a computer");
    console.input(Input::Typing(hearth_design::text_entry::Input::Typed('1')));
    console.input(Input::Typing(hearth_design::text_entry::Input::Done));
    check.home(&mut console, "Keyboard", "an address that is none");
    Ok(())
}

fn pairing(check: &mut Check, scale: UiScale) -> Result<()> {
    let mut console = searching(scale)?;
    console.computers(Event::Found(vec![found(COMPUTER, 30)]));
    console.press(Action::Accept);
    check.home(&mut console, "WaitingLine", "contacting a computer");
    console.computers(Event::Digits("0482".to_owned()));
    check.home(&mut console, "WaitingLine", "the digits of a pairing");
    console.computers(Event::Digits("7315".to_owned()));
    check.home(&mut console, "WaitingLine", "digits that expired");
    console.computers(Event::PairingFailed(PairingFailure::WrongDigits));
    console.computers(Event::Digits("9048".to_owned()));
    check.home(&mut console, "WaitingLine", "wrong digits");
    for failure in [PairingFailure::Unreachable, PairingFailure::Other] {
        console.computers(Event::PairingFailed(failure));
        check.home(
            &mut console,
            "ComputerPairing",
            &format!("a pairing that failed, {failure:?}"),
        );
    }
    Ok(())
}

/// The page of the computer that is paired.
fn on_page(scale: UiScale) -> Result<Console> {
    let mut console = on_add(scale)?;
    console.press(Action::Accept);
    Ok(console)
}

fn page(check: &mut Check, scale: UiScale) -> Result<()> {
    let mut console = on_page(scale)?;
    check.home(&mut console, "ComputerPage", "a computer");
    console.presses(&[Action::Down, Action::Accept]);
    check.home(
        &mut console,
        "ForgetComputerDialog",
        "forgetting a computer",
    );

    let mut console = Console::with_computer(1, scale)?;
    console.suspend();
    console.presses(&[Action::Down, Action::Accept]);
    console.presses(&[Action::Down, Action::Accept, Action::Down]);
    check.home(
        &mut console,
        "ComputerPage",
        "a computer whose game is open",
    );
    Ok(())
}

fn choosing(check: &mut Check, scale: UiScale) -> Result<()> {
    let id = computer()?.id;
    let reading = || -> Result<Console> {
        let mut console = on_page(scale)?;
        console.press(Action::Accept);
        Ok(console)
    };
    let offered = |console: &mut Console, games| {
        console.computers(Event::Offered {
            computer: id,
            games,
        });
    };
    let mut console = reading()?;
    check.home(&mut console, "ProgressBar", "reading the games");
    let titles = [GAME, OTHER_GAME, "Copper Tide", "Moss Hollow", "Quartz"];
    let games = (1..).zip(titles).map(|(number, title)| OfferedGame {
        number,
        title: title.to_owned(),
        added: number == 1,
    });
    offered(&mut console, Ok(games.collect()));
    check.home(&mut console, "ComputerGames", "no game chosen");
    console.press(Action::Down);
    check.home(&mut console, "ComputerGames", "a game not chosen");
    console.press(Action::Accept);
    console.presses(&[Action::Down, Action::Accept]);
    check.home(&mut console, "ComputerGames", "games chosen");
    console.presses(&[Action::Down; 3]);
    check.home(&mut console, "ComputerGames", "a game already added");
    console.presses(&[Action::Up; 5]);
    check.home(&mut console, "ComputerGames", "adding the games chosen");
    console.press(Action::Accept);
    check.home(&mut console, "ProgressBar", "games being added");

    for answer in [
        Ok(Vec::new()),
        Err(ComputerFailure::Unreachable),
        Err(ComputerFailure::NotPaired),
        Err(ComputerFailure::Other),
    ] {
        let mut console = reading()?;
        let scene = format!("the games of a computer, {answer:?}");
        offered(&mut console, answer);
        check.home(&mut console, "ComputerGames", &scene);
    }
    Ok(())
}

fn titles(check: &mut Check, scale: UiScale) -> Result<()> {
    let mut console = Console::with_computer(3, scale)?;
    check.home(&mut console, "RecentView", "home on a game of a computer");
    console.presses(&[Action::Option, Action::Down, Action::Accept]);
    check.home(
        &mut console,
        "GameDetails",
        "details of a game of a computer",
    );

    let mut console = Console::with_computer(3, scale)?;
    console.suspend();
    check.home(
        &mut console,
        "RecentView",
        "home, a game open on a computer",
    );
    check.companion_title(&mut console, "companion, a game open on a computer");
    Ok(())
}

fn starts(check: &mut Check, scale: UiScale) -> Result<()> {
    let id = computer()?.id;
    let step = |step: StartStep| -> Result<Console> {
        let mut console = Console::with_computer(3, scale)?;
        console.press(Action::Accept);
        console.input(Input::ComputerStart(step));
        Ok(console)
    };
    let mut console = step(StartStep::Waking {
        computer: id,
        since: Instant::now(),
    })?;
    check.home(&mut console, "WakingDialog", "waking a computer");
    for title in [Some(OTHER_GAME.to_owned()), None] {
        let scene = format!("another game open on the computer, {title:?}");
        let mut console = step(StartStep::OtherOpen { title })?;
        check.home(&mut console, "CloseThereDialog", &scene);
    }
    for failure in [
        StartFailure::Computer(ComputerFailure::Unreachable),
        StartFailure::Computer(ComputerFailure::NotPaired),
        StartFailure::CannotShow,
    ] {
        let mut console = step(StartStep::Failed(failure))?;
        check.home(
            &mut console,
            "StartRefusedDialog",
            &format!("a start that a computer refused, {failure:?}"),
        );
    }
    let mut console = step(StartStep::Failed(StartFailure::NotOffered))?;
    check.view(
        &mut console,
        "NoticeLayer",
        "NoticeLayer",
        "notice of a game no longer offered",
    );
    console.presses(&[Action::Option, Action::Down, Action::Accept]);
    check.home(
        &mut console,
        "GameDetails",
        "details of a game no longer offered",
    );
    Ok(())
}

/// What the console says of a game that goes on on its computer when it stops.
fn power(check: &mut Check, scale: UiScale) -> Result<()> {
    let mut console = Console::with_computer(3, scale)?;
    console.play();
    console.press(Action::Quick);
    // Power is the last entry.
    console.presses(&[Action::Down; 9]);
    console.press(Action::Accept);
    check.menu(
        &mut console,
        "PowerMenu",
        "power menu, a game of a computer",
    );

    let mut console = Console::with_computer(3, scale)?;
    console.play();
    // It powers off then.
    console.input(Input::SleepAvailable(false));
    console.input(Input::Battery(Some(Battery {
        percent: 2,
        charge: Charge::Discharging,
        warning: Warning::Critical,
    })));
    check.menu(
        &mut console,
        "CriticalBattery",
        "a battery almost empty, a game of a computer",
    );

    let mut console = Console::with_computer(3, scale)?;
    console.suspend();
    console.input(Input::Update(updates::Report::Ready {
        version: VERSION.to_owned(),
    }));
    console.presses(&[Action::Down, Action::Right, Action::Accept]);
    console.presses(&[Action::Down; 5]);
    console.presses(&[Action::Right, Action::Accept]);
    check.home(
        &mut console,
        "UpdateStage",
        "an update ready, a game of a computer",
    );
    Ok(())
}

fn notices(check: &mut Check, scale: UiScale) -> Result<()> {
    let id = computer()?.id;
    let mut notice = |console: &mut Console, scene: &str| {
        check.view(console, "NoticeLayer", "NoticeLayer", scene);
    };
    for exit in [ComputerExit::ConnectionLost, ComputerExit::ClosedThere] {
        let mut console = Console::with_computer(3, scale)?;
        console.play();
        console.input(Input::GameExited(Exit::Computer(exit)));
        notice(&mut console, &format!("notice of a game, {exit:?}"));
    }
    let mut console = Console::with_computer(3, scale)?;
    console.suspend();
    notice(&mut console, "notice of a game that stays open");
    console.input(Input::GameLeftOpen);
    console.input(Input::GameExited(Exit::Normal));
    notice(&mut console, "notice of a game left open");
    for games in [0, 1, 12] {
        let mut console = Console::with_computer(3, scale)?;
        console.computers(Event::Added {
            computer: id,
            games,
        });
        notice(&mut console, &format!("notice of {games} games added"));
    }
    Ok(())
}

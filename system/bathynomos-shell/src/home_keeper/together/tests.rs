//! What two consoles say to each other, in the orders that a network gives it.

use std::cell::{Cell, RefCell};

use super::super::sent;
use super::super::tests::{Console, TestResult, open_game};
use super::*;

/// What another console says of a game that seeks, and of the yes of its player.
fn stance(console: &Console, seeks: bool, yes: Option<Yes>) -> Stance {
    Stance {
        game: Some(open_game(console, "cable", seeks).into()),
        yes,
        no: None,
        asks: false,
    }
}

fn yes(is_answer: bool) -> TestResult<Yes> {
    let number = YesNumber::new()?;
    Ok(Yes { number, is_answer })
}

/// A friend, and a console whose key is the higher, which waits for the link of that friend.
fn friend_and_console() -> TestResult<(Console, Console)> {
    let (one, other) = (Console::new("Salon")?, Console::new("Friend")?);
    let is_first = one.library.home_key()? < other.library.home_key()?;
    Ok(if is_first { (one, other) } else { (other, one) })
}

/// The last report of who there is to play with, and of a player who does not.
#[derive(Default)]
struct Played {
    partners: RefCell<Vec<Partner>>,
    alone: Cell<Option<NotLinked>>,
}

impl Played {
    fn note(&self, report: Report) {
        match report {
            Report::Partners(partners) => drop(self.partners.replace(partners)),
            Report::PlaysAlone(_, why) => self.alone.set(Some(why)),
            _ => {}
        }
    }

    fn is_asked(&self) -> bool {
        let partners = self.partners.borrow();
        partners.iter().any(|one| one.agrees || one.game.seeks)
    }
}

#[test]
fn a_yes_heard_after_its_link_asks_nothing() -> TestResult {
    let (friend, salon) = friend_and_console()?;
    let from = salon.befriend(&friend)?;
    let played = Played::default();
    let mut keeper = salon.keeper_without_program(|report| played.note(report));
    let theirs = yes(true)?;
    keeper.open_to_play(Some(open_game(&salon, "cable", true)));
    keeper.hear_stance(from, stance(&friend, true, None));
    keeper.answer_partner(device_id(&from), true);
    let agreed = keeper.together.agreed.as_ref().ok_or("no yes")?;
    let agreement = Agreement {
        from: theirs.number,
        to: agreed.yes.number,
    };
    let seat = keeper.together.seat.clone();
    assert!(seat.take(&from, theirs.number).is_none(), "another yes");
    assert!(seat.take(&from, agreement.to).is_some());
    keeper.link_came(from, agreement);
    keeper.hear_stance(from, stance(&friend, true, Some(theirs)));
    assert!(!played.is_asked());
    assert_eq!(played.alone.get(), None);

    // Its player gave up as the link was made.
    let no = Some(No {
        to: agreement.to,
        why: NotLinked::Declined,
    });
    let gives_up = Stance {
        no,
        ..stance(&friend, true, None)
    };
    keeper.hear_stance(from, gives_up);
    assert_eq!(played.alone.get(), Some(NotLinked::Declined));
    Ok(())
}

#[test]
fn a_yes_ends_with_the_game_it_was_said_to() -> TestResult {
    let (friend, salon) = friend_and_console()?;
    let from = salon.befriend(&friend)?;
    let played = Played::default();
    let mut keeper = salon.keeper_without_program(|report| played.note(report));
    let game = open_game(&salon, "cable", false);
    let asks = stance(&friend, false, Some(yes(false)?));
    keeper.open_to_play(Some(game.clone()));
    keeper.hear_stance(from, asks.clone());
    assert!(played.is_asked());
    keeper.open_to_play(None);
    keeper.open_to_play(Some(game));
    keeper.hear_stance(from, asks);
    assert!(!played.is_asked());
    Ok(())
}

#[test]
fn an_answer_to_a_player_who_gave_up_asks_nothing() -> TestResult {
    let (friend, salon) = friend_and_console()?;
    let from = salon.befriend(&friend)?;
    let played = Played::default();
    let mut keeper = salon.keeper_without_program(|report| played.note(report));
    keeper.open_to_play(Some(open_game(&salon, "cable", false)));
    keeper.hear_stance(from, stance(&friend, false, None));
    for plays in [true, false] {
        keeper.answer_partner(device_id(&from), plays);
    }
    keeper.hear_stance(from, stance(&friend, false, Some(yes(true)?)));
    assert!(!played.is_asked());
    keeper.hear_stance(from, stance(&friend, false, Some(yes(false)?)));
    assert!(played.is_asked(), "they ask anew");
    Ok(())
}

#[test]
fn a_game_that_seeks_again_and_again_asks_a_few_times_only() -> TestResult {
    let (friend, salon) = friend_and_console()?;
    let from = salon.befriend(&friend)?;
    let played = Played::default();
    let mut keeper = salon.keeper_without_program(|report| played.note(report));
    keeper.open_to_play(Some(open_game(&salon, "cable", true)));
    for turn in 0..=sent::MAX_ASKED {
        keeper.hear_stance(from, stance(&friend, true, None));
        assert_eq!(played.is_asked(), turn < sent::MAX_ASKED, "turn {turn}");
        keeper.answer_partner(device_id(&from), false);
        keeper.hear_stance(from, stance(&friend, true, None));
        assert!(!played.is_asked(), "turn {turn}");
        keeper.hear_stance(from, stance(&friend, false, None));
    }
    Ok(())
}

#[test]
fn a_console_that_says_much_is_answered_once_at_a_time() -> TestResult {
    let (friend, salon) = friend_and_console()?;
    let from = salon.befriend(&friend)?;
    let mut keeper = salon.keeper_without_program(drop);
    keeper.open_to_play(Some(open_game(&salon, "cable", false)));
    for _ in 0..100 {
        let asks = Stance {
            asks: true,
            ..stance(&friend, true, Some(yes(false)?))
        };
        keeper.hear_stance(from, asks);
    }
    assert_eq!(keeper.awaited_answers.len(), 1);
    Ok(())
}

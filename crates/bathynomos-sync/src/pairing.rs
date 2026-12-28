//! What the shell checks of the events of the program.

use bathynomos_peer::{Digits, Event, Introduction, is_device_name};

/// Devices that add one at the same time, far above what a home has.
const MAX_CANDIDATES: usize = 64;

/// The pairing under way, as the shell saw it. It signs the entry of a device upon
/// [`Event::Paired`], so the program may say that only of the device whose digits the player
/// confirmed.
#[derive(Default)]
pub(crate) struct Pairing {
    compared: Option<(Digits, Box<Introduction>)>,
    is_confirmed: bool,
}

impl Pairing {
    /// The player compared `digits`. Others may have come since they were shown.
    pub(crate) fn answer(&mut self, digits: Digits, are_the_same: bool) {
        if self
            .compared
            .as_ref()
            .is_some_and(|(shown, _)| *shown == digits)
        {
            self.is_confirmed = are_the_same;
        }
    }

    /// Takes note of an event. False for one that no sound program tells.
    pub(crate) fn hear(&mut self, event: &Event) -> bool {
        match event {
            Event::Candidates(candidates) => {
                candidates.len() <= MAX_CANDIDATES
                    && candidates.iter().all(|one| is_device_name(&one.name))
            }
            Event::Compare { digits, with } => {
                *self = Self {
                    compared: Some((*digits, with.clone())),
                    is_confirmed: false,
                };
                is_device_name(&with.name)
            }
            Event::Paired {
                with, transport, ..
            } => {
                let pairing = std::mem::take(self);
                pairing.is_confirmed
                    && pairing
                        .compared
                        .is_some_and(|(_, compared)| compared == *with)
                    && with.is_proven(transport)
            }
            Event::PairingFailed(_) => {
                *self = Self::default();
                true
            }
            _ => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use bathynomos_peer::{DeviceKind, Digits, PairingFailure, PublicKey, Random, SecretKey, Side};

    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn device(name: &str) -> Result<(Introduction, PublicKey), Box<dyn std::error::Error>> {
        let transport = SecretKey::generate()?;
        let key = SecretKey::generate()?;
        Ok((
            Introduction::new(&key, &transport, DeviceKind::Console, name),
            transport.public(),
        ))
    }

    fn digits_of(event: &Event) -> Result<Digits, &'static str> {
        match event {
            Event::Compare { digits, .. } => Ok(*digits),
            _ => Err("no digits"),
        }
    }

    fn compare(with: &Introduction) -> Result<Event, Box<dyn std::error::Error>> {
        let side = Side {
            key: with.key,
            transport: with.key,
        };
        let random = Random::generate()?;
        Ok(Event::Compare {
            digits: Digits::new((&side, &random), (&side, &random)),
            with: Box::new(with.clone()),
        })
    }

    fn paired(with: &Introduction, transport: PublicKey) -> Event {
        Event::Paired {
            with: Box::new(with.clone()),
            transport,
            address: ([127, 0, 0, 1], 1).into(),
        }
    }

    #[test]
    fn only_a_device_that_the_player_confirmed_is_paired() -> TestResult {
        let (one, transport) = device("One")?;
        let (other, other_transport) = device("Other")?;

        let mut pairing = Pairing::default();
        assert!(!pairing.hear(&paired(&one, transport)), "never compared");
        assert!(pairing.hear(&compare(&one)?));
        assert!(!pairing.hear(&paired(&one, transport)), "not confirmed");

        for (with, transport, is_sound) in [
            (&other, other_transport, false),
            (&one, other_transport, false),
            (&one, transport, true),
        ] {
            let shown = compare(&one)?;
            assert!(pairing.hear(&shown));
            pairing.answer(digits_of(&shown)?, true);
            assert_eq!(pairing.hear(&paired(with, transport)), is_sound);
        }
        assert!(!pairing.hear(&paired(&one, transport)), "told once");
        Ok(())
    }

    #[test]
    fn an_answer_holds_for_the_digits_it_was_given_to() -> TestResult {
        let (one, transport) = device("One")?;
        let mut pairing = Pairing::default();
        let (first, second) = (compare(&one)?, compare(&one)?);
        pairing.answer(digits_of(&first)?, true);
        assert!(pairing.hear(&first));
        assert!(!pairing.hear(&paired(&one, transport)));

        // The answer comes once another attempt has taken the place of the first.
        assert!(pairing.hear(&first));
        assert!(pairing.hear(&second));
        pairing.answer(digits_of(&first)?, true);
        assert!(!pairing.hear(&paired(&one, transport)));

        assert!(pairing.hear(&second));
        pairing.answer(digits_of(&second)?, true);
        assert!(pairing.hear(&Event::PairingFailed(PairingFailure::Lost)));
        assert!(!pairing.hear(&paired(&one, transport)));
        Ok(())
    }

    #[test]
    fn a_name_that_no_device_can_have_is_not_shown() -> TestResult {
        let (one, _) = device("One\nTwo")?;
        assert!(!Pairing::default().hear(&compare(&one)?));
        Ok(())
    }
}

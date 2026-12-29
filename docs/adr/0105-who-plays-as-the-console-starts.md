# 0105: The console asks who plays as it starts, not before each game

Status: accepted (2026-12-29). Amends [0029](0029-player-profiles.md) and [0087](0087-a-theme-for-each-profile.md).

## Context
The console started on the home of the last player and asked who plays before each game, as the Switch does. Since then a profile decides much more than the saves: the order of home, its favourites and its [theme](0087-a-theme-for-each-profile.md). Someone else who turns the console on lands in the interface of another player, and finds out only as they start a game. The project owner asked for the choice at start that a PlayStation has.

## Decision
- **With two profiles or more, the console asks who plays before it shows a home**: as it starts, and as it wakes with no game open. The last player is focused, so one press of A goes on as before.
- **It no longer asks before each game.** The answer holds until the next start or wake; [Profiles](../design/content.md#profiles) changes it meanwhile.
- **A game that is open comes back as it was**, without a question: it belongs to the current profile, and a wake is most often its player's.
- **The screen takes the theme of the focused profile**, so that a player recognises theirs before choosing. It is the one screen beside Home that shows the picture of a theme, which is there for as long as the question.
- **One switch, on at first, chooses between the two questions.** Off, the console starts on the last player's home and asks before each game. It is a setting of the console, not of a profile: it acts before a profile is chosen.
- **The question is a place of the Profiles screen**, not a screen of its own: the same row of tiles, the same change of profile and the same failures.

## Alternatives rejected
- **Asking at start and before each game**: the same question twice in a row for whoever starts the console to play.
- **Asking at every wake, over an open game too**: the player who put the console to sleep in a game would have one more press to go back to it.

## Consequences
- A player who takes the controller without a sleep in between plays with the saves of the one before, unless they change profile. The switch brings the former question back.
- A shell that starts again after a failure does not ask: the player is in the middle of something.

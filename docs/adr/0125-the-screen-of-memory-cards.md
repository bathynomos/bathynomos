# 0125: The screen of a memory card is the second screen of its game

Status: accepted (2027-01-02). Extends [0047](0047-a-phone-as-second-screen.md) to games whose second screen is not the console's.

## Context
The memory cards of the Dreamcast have a screen of 48 by 32 points, which a player sees in the controller. Some games put there what the other players must not see, or the health of a character that the picture does not show. Flycast draws it over the picture of the game, or not at all.

BathynomOS already places two screens: on two displays, on a phone, or together on one ([multi-screen.md](../design/multi-screen.md)).

## Decision
**The cards have a window of their own, as screen 1 of the game.** The compositor places it as that of any game with two screens. The host tells it that this one is optional: the compositor knows that the game can do without it, and nothing of cards.

- **With a second display, or a phone, the cards are on it** and the game keeps the whole of the first.
- **On one display the game is alone until the player asks.** The cards are an extra, and the game must not get smaller for one: the automatic layout leaves an optional screen out, from the first picture on. The "Layout" row then has two values, "One screen" and "One larger", and the choice is remembered for each game. The layouts that give both screens one scale are left out: a card has a tenth of the lines of the game and would be a stamp. So is "Swap screens": nobody plays with the game in the small place.
- **All the cards are in one window**, in the order of the players, in the rows and columns that show them the largest. Each controller shows the card in its first slot, which is the one in its window.
- **Their points stay sharp**, in the colours of the glass, whatever the player chose for the picture of the game.
- **The window is drawn when a card changes**, so that it costs a frame now and then, and nothing in a game that does not use it.

The core gives the host the points by a private command of libretro's interface ([engine-manifest.md](../../protocols/engine-manifest.md)), in a patch of ours. Every game of the console has the window: whether a game writes to the cards is known only once it does, and a window that comes and goes would change the displays in play.

## Alternatives
- **Over the picture**, as the core does: it hides a part of the game, and no second display can have it.
- **Cut out of a larger picture of the core**, as the two screens of a DS: the core would draw the cards on the GPU at each frame, at the scale of the game.

## Consequences
- With two displays, a Dreamcast game that leaves the cards empty shows an empty card on the second, where a one-screen game leaves the time.
- The sounds and the clock of a card, and the games that it runs by itself away from the console, are not covered.

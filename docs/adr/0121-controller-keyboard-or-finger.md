# 0121: The interface follows what the player uses: a controller, a keyboard or a finger

Status: accepted (2027-01-02), built in part: the keyboard is; the finger still has what [0058](0058-home-by-touch.md) gives it. Amends 0058, which keeps most screens from a finger, and [0011](0011-input-focus-in-the-compositor.md) (the keys of a keyboard).

## Context
BathynomOS is made for a controller, and everything works with one alone. That stays. But someone may install it on a laptop before owning a controller, and a convertible laptop is used in turn with its keys, with a controller and, folded, with a finger alone. Until now a keyboard moved the focus, accepted and went back, and nothing more: no options, no tabs, no "Sort and filter". The hints showed the buttons of a controller that was not there. A finger opened games and apps, and no setting.

## Decision
**A controller, a keyboard and a finger each reach every screen, and what was used last says what is drawn.** Nothing is chosen in Settings, and the three can take turns at any press.

- **A controller**: its buttons in the hints, as before.
- **A keyboard**: its keys in the hints. A keyboard counts from its first key, or at once where no controller is there. A press on a controller gives the hints back to it.
- **A finger**: no ring of focus and no hint, and buttons for what the hints told: back at the top left, quick access at the top right, a long press for the options. A direction or a button brings the focus back where it was.
- **The shell knows what was used**: keys reach it as keys and presses as those of a controller, so the protocol does not change. What is printed on a controller stays known apart, for the pages that show one.

### The keys
Only keys that every keyboard has, those of a Chromebook included, which has neither Menu nor Page Up. Page Up and Page Down work where they are, and no hint shows them.

| Key | As |
|---|---|
| Arrows, Enter, Escape | The directions, A, B |
| Space | ≡, options |
| F | Y, the action of the screen |
| Tab, Shift and Tab | R1, L1 |
| Shift and Down, Shift and Up; Page Down, Page Up | R2, L2 |
| Super | HOME, held too |

A key releases what it pressed, even if Shift was let go in between. While text entry shows, the keys type.

### Games
A game is played with a controller or a keyboard. No buttons are drawn over it for a finger.

## Alternatives rejected
- **Hints for the keyboard and the controller side by side.** Twice as much to read, half of it always useless.
- **Letting the compositor say what was used.** It would repeat what the shell receives anyway.
- **A setting for the kind of hints.** Whoever changes hands would have to come back to it.
- **The Menu key and Page Up as the keys shown.** Many laptops lack them.
- **Buttons on the screen to play by touch.** The project owner declined them: they hide the picture, and nothing under a thumb tells where a button is.
- **A cursor moved by a touchpad.** BathynomOS has none, and a second way to point would have to be drawn on every screen.

## Consequences
- The glyphs of Kenney Input Prompts gain ten keys.
- A hint can be two or three glyphs, as Shift and Tab is.
- The failure screen and the self-test follow the same rule.

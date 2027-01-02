# 0125: The app tells a game by what is in its file, and keeps its updates with it

Status: accepted, built. Completes [0091](0091-the-preparation-tool.md) and [0117](0117-plugins-of-the-preparation-tool.md), with the numbers of [0055](0055-updates-and-add-ons-of-imported-games.md).

## Context
The app named a game after its file until it was prepared. Whoever copies a game names its file for themselves: `0004000000123400 Quest (CTR-P-AAAA) (E).legit.cia` is a name that a tool gave. The same name was looked for among the covers, where it finds nothing. An update stood in the list as a second game, under the same title.

A file often says what it is:

| Games | What their files say | Read when encrypted |
|---|---|---|
| Nintendo 3DS, a title to install | Its number, whether it is a game, an update or an add-on, its version, and its names in up to twelve languages | Yes: its metadata and its last part never are |
| Nintendo 3DS, a cartridge | Its number, and its names | Its number alone |
| Nintendo DS | Its names in six to eight languages, in its banner | They are not encrypted |
| GameCube and Wii | The code of the game, which the lists of titles ([0018](0018-game-library.md)) have in their serials | The header of a disc never is |
| Cartridges | Nothing sure: a game that players changed keeps the code of the original | |

## Decision
- **The title is**, in order: what the player wrote, what the game says in the language of the player, the title that the lists have, the one a plugin proposes, then the name of the file, without what a tool added to it. English stands for a language that the game does not have.
- **It is known as soon as the game is in the list**, and is the one in the package. A cartridge is read whole for that, since only its digest tells it from a game that players changed. A disc is not: its code is enough, but for the few that two games share, whose title waits for the preparation.
- **Covers are looked for by the English name**, which is the one that the sites know.
- **An update or an add-on goes in the row of its game**, whichever was added first. The row says so under the title, its size counts all, and what goes with the game is listed beside it, where the player can take each away. They are prepared together, by the same plugins when those can.
- **One whose game is not there has a row of its own that says so.** It is not chosen at first, since it is of no use without the game; the player whose console has the game chooses it.
- **The console is told nothing new.** It joins an update to its game by their numbers (0055), so the app copies the update beside the package as it is.

## Consequences
- An encrypted cartridge of the Nintendo 3DS keeps the name of its file in the list. It gets its own title when it is prepared, once a plugin gave back a game that can be read.
- A game of the DS that players changed has the name of the original, as on its own console.
- Discs of the PlayStation, the PSP and the Dreamcast keep the name of their file, as do games in an archive but for cartridges.

## Alternatives rejected
- **One package with the game and its update**: the console would need a second way to take updates in, and a package to replace each time that an update comes.
- **Asking the player which game an update is for**: it says so itself.
- **Asking a site for titles**: the app works without a network, and what a player has is nobody's business.

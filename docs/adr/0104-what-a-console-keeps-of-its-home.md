# 0104: What a console keeps of its home, and what it takes from it

Status: accepted (2026-12-28). Applies [0046](0046-saves-and-profiles-across-consoles.md) and [0070](0070-one-home-of-paired-devices.md) in `bathynomos-library`, for "Local sync". Sets the history that 0046 left open.

## Context
0046 and 0070 say what the consoles of a home share. They leave open where a console keeps it, how much, and what it checks of what arrives. The network is hostile, and so is a paired console that was stolen: it has the rights of any other until its removal is known.

## Decision

### Where it is
- **What names the console is a file**, `<data>/home/device.json`, which only the user of the session reads: its two keys, the signed list of devices, the friends, the revision of its list of games. A database repaired in part could lose the removal of a stolen device. One write replaces the file, so a console is in one home or in another, never in between.
- **What can be told again is in tables**: players, favourites, play times, layouts, the lists of games. They are lost with the database without losing a save.
- **Saves that wait beside the current one, or that are carried for another console, are directories** with the save described in `save.json` and its files under their digests. A link or a mark of an overlay is only a word there, until the save takes its place.
- **An earlier save is a whole save directory**, as 0046 replaced it. Its record goes with it.

### Saves
- **What arrives always waits first**, whole and durable, and what follows is worked out from the records alone. It can so be done again after a power cut at any step.
- **The history of a game** keeps the save of the session before, of the day before and of the week before, or only the first from 100 MB, within 1 GB for all the games. What a choice, an arrival or a return replaced stays through five more sessions, on whatever console, and no limit of size takes it. Of what one app or one console replaced, ten stay at most: the first, which the player had before it, and the last nine. A newer save of the same session, as each pause of a game sends one, only updates it.
- **The data of an app never leaves**, and takes no part in any of this: it holds sign-ins. A save whose game the library has no trace of stays too, unless it is a container of [0013](0013-game-saves.md).
- **A set of discs with two ids** is one game for saves, favourites and play times, when either id is that of one of its discs, for a disc of one file, or that of all.

### Games
- **A game is told once its files were read**: the list has the digest of them all. That is worked out once for each game, apart from the interface.
- **Only a game that the player asked for on this console is received**, from the home or from a friend. A stolen console can so fill no disk.
- **It passes the checks of an import**: the paths, the sizes, the room, then the type of its files and its id, worked out again from them. A file that no import would have taken with the game refuses it.
- **The id of a game from an installer is taken at its word**: it is the digest of an installer that is not sent.
- **What a recipe installs is not sent**, since the recipe gives it again.

## Alternatives rejected
- **The keys and the devices in the database**: as above.
- **The files that two earlier saves share, kept once**: it saves room, and an earlier save is no longer a directory that can take its place in one step.
- **A received save put straight in its place**: a second path for the case where both moved forward, and one more for the power cut between the two.
- **Every game that a paired console offers**: convenient between two consoles of one player, and all it takes to fill the disk of the other.

## Consequences
- A lost `device.json` makes a new console, which is paired again. Saves and games stay.
- A console tells nothing of a game with an update ([0055](0055-updates-and-add-ons-of-imported-games.md)) before that record is built, and refuses one that has it.
- A set whose discs have several files each, completed on one console and imported whole on another, is still two games.

## What would change it
Saves so large that five sessions of them fill a console; players who send many games to one another and tire of accepting each.

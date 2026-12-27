# 0073: What a player engine may declare

Status: accepted (2026-12-24). Amends [0020](0020-offline-first-and-player-engines.md), which describes the manifest of a player engine as every key of the engine manifest plus a few of its own, and [0029](0029-player-profiles.md) and [0046](0046-saves-and-profiles-across-consoles.md), which know one save directory for a profile's game.

## Context
0020 was written when an engine was a list of systems and a command line. Since then the manifest gained the installers of Windows games ([0054](0054-installers-of-windows-games.md)), the preparation of recipes ([0041](0041-recipes.md)) and settings as placeholders. Building player engines also showed what a program that knows nothing of BathynomOS needs.

## Decision
- **No `install`, no `prepare`.** Both serve files that other parts of BathynomOS give to its own engines, under contracts that change with them. A player engine that has one is refused.
- **Not `native`.** The content of a native game is a recipe, which only `bathynomos-native` reads. Every other system can be run by a player engine, `pc` included: BathynomOS's engine still runs the installers, and the player's engine gets the directory they wrote.
- **`network = true` gives an engine the network of [0083](0083-the-network-of-a-program.md#engines-of-the-player)**, that of the recipes. The scenario `native-game` proves the conditions that 0020 sets: names are resolved from the sandbox, and only the resolver listens on the console. The dialog that adds the engine says that it uses the network, and so does its page.
- **Placeholders inside an argument.** `--data={engine_data}/state` works, as in recipes. A brace without its other is refused. `{player}` never starts an argument, where a name could be read as an option.
- **The language in the engine's own words.** `[settings.language]` translates `{language}`, with the rules of [0041](0041-recipes.md#part-of-the-console): it must have `other`. The engine's word can be empty, so an argument that has `{player}` never starts with `{language}` either. No other setting has a table: any other is refused.
- **The sockets of native programs.** In its empty network, a player engine may create netlink and Internet sockets, whatever its system. SDL finds no controller without the first.
- **One engine per declared system.** Two player engines that declare the same `x-` system are both refused, as two that declare the same extension are. Several may run a system that BathynomOS knows, since the player chooses.
- **The engine in use** is the one the player chose, else BathynomOS's own, else the first by id. A choice whose engine is gone counts for nothing, and holds again if the engine comes back.
- **Each engine keeps its own saves of a game.** Two engines of one system rarely read each other's files, and one could overwrite what it does not know. A player engine gets a directory of its own, `<game id>.<engine id>/`, beside that of BathynomOS's engine, so changing engine changes the save that the game finds, and changing back finds the first again. The screen where the player chooses says so. To the player they are one save of the game: the storage page counts them together and deletes them together. Those of a player engine stay on this console: its id says neither its version nor what its files are, so nothing tells whether another console could read them. A record that sends them, or keeps earlier ones, gives them a history of their own, `history/<profile id>/<game id>.<engine id>/`.
- **Files imported for an engine** go flat into `import_dir`, under their own names, and replace files of the same names. The engine writes in that directory, so BathynomOS follows no link there, and a name that is a directory or a link is skipped and reported.
- **An archive makes at most 65,535 files and directories**, counting the directories that its paths imply: a small archive of deep paths could otherwise fill the memory of the shell that lists it.
- **Links on a drive are not followed** when files are imported: one could lead to the library or to a save, which the engine must not see.
- **No removal while playing.** 0020 leaves the game running. Its engine's files, cache and data would go from under it, so removing an engine, like replacing it, is refused while one of its games is open: the player closes the game first. Turning developer mode off deletes nothing and still leaves the game running.
- **What an engine keeps goes with it.** Left behind, the files that the player imported for it would fill the storage with nothing to show or delete them. The saves of its games are BathynomOS's and stay. Replacing an engine keeps everything.
- **An end by SIGTERM is a normal one.** A shell that restarts does not know what the one before asked, and nothing else sends that signal. A program that answers it with an error status of its own, or that had to be killed, is then reported as a crash if the shell went during the stop.

## Consequences
- `HOME` is not set for a player engine: a program that insists on it starts from a script of the engine, which receives `{engine_data}`.
- An engine without `org.bathynomos.Game1` takes no change of settings while its game is open: they apply at the next start, for those that `exec` passes.
- The extensions that the library uses are given to `bathynomos-games` by the library, which owns that list.
- The scenario `player-engine` checks in a virtual machine, with a gamepad alone, that an engine is added and given a file, runs a game of a system it declares without reaching a network, and that the game finds its save after a restart. The engine runs from the state partition, which therefore must allow programs to run.

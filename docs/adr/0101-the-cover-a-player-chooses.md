# 0101: The cover a player chooses

Status: accepted (2027-01-02); what is not built yet is at the [end](#order). Amends [0021](0021-game-visuals.md): a chosen cover comes before the others. Extends [0041](0041-recipes.md) with recipes that bring covers, and amends [0091](0091-the-preparation-tool.md): the preparation tool can fetch a cover with the player's own key.

## Context
A game has the cover of its package, or of the image beside it when it was imported ([0021](0021-game-visuals.md)). The player cannot change it afterwards, nor give one to a game that came without. The project owner wants the player to choose the picture of a game, also among those that players share online, and wants the online part to be something a player adds: not everyone has a use for it.

[0020](0020-offline-first-and-player-engines.md) decides the order: the choice is complete offline, and an online source only adds to it.

What others do, read in their code or documentation on 2026-12-27:

| Program | How the picture is chosen |
|---|---|
| [SteamGridDB's own plugin for the Steam Deck](https://github.com/SteamGridDB/decky-steamgriddb) | "Change artwork" in the menu of a game; a grid of the site's pictures with filters; or a file of the console |
| [Heroic](https://github.com/Heroic-Games-Launcher/HeroicGamesLauncher) | A search with the title of the game, the list of games when several answer, then a grid. Each player enters a key of their own |
| [Cartridges](https://github.com/kra-mo/cartridges) | The first upright picture of the first game found, taken by itself, with the player's own key |
| [ES-DE](https://gitlab.com/es-de/emulationstation-de/-/blob/master/USERGUIDE.md) | Scrapes the whole library; its interactive mode asks which game was meant and lets the player correct the search |

### SteamGridDB
Its [terms](https://www.steamgriddb.com/terms), dated 2019-07-31, and its [API](https://www.steamgriddb.com/api/v2), version 2, read on 2026-12-27 and 2027-01-02:

- **An application may use the API.** The site documents it for that and lists open-source launchers that use it. The terms allow "personal, non-commercial use" and forbid "any automated use of the Site, the Service or the related systems", which could be held against a program that asks by itself.
- **The key belongs to a person.** It comes with an account, and the terms forbid letting someone else use that account.
- **No limit of requests is published.** Launchers report the answer 429.
- **No credit is asked for.** The API gives the author of each picture.
- **The pictures are made by its users**, often from the art of a game. A player can be shown them; BathynomOS can neither ship nor publish any.
- **A game is found by its name**, not by a hash.

## Decision
### Choosing, without a network
- **"Cover" is an action of a game's page**, for every game and app of the library. It opens a T2 Grid of pictures, each drawn as the library will draw it.
- **The first picture is the game's own**, the one that 0021 gives it, or its plain tile. Choosing it is how the player goes back. A mark shows the picture in use, and one chosen before is listed second.
- **Then those of the USB drive**: its PNG and JPEG images, found within the limits of the scan of games. Those whose name holds the title of the game come first, then the others by name. The 5,000 best by that order are looked at, and 500 shown. Images inside archives are not listed. Without a drive, the page says to connect one; its images show once its folders are read, after those of the drives that were there.
- **A applies the picture and goes back to the game's page**, which shows it large. Nothing is confirmed, since nothing is lost.
- **The checks are those of 0021.** An image that fails them is not shown.
- **The chosen picture is a copy, kept apart from the game's own**, in `/var/lib/bathynomos/library/chosen-covers/<game id>.<SHA-256>.<png|jpg>`, on the console even when the game is on another drive. It wins over every source of 0021. It stays when the game is imported again or updated, and is deleted with the game. The game's own cover is never written over.
- **It is the console's, not a profile's**, like the title and the library itself.

### A source of covers is a recipe
- **A new type of recipe, `covers`**, brings a program that finds covers ([cover-source.md](../../protocols/cover-source.md)). Any site or server can have one; the console knows none of them, and has nothing of its own that asks online for a cover.
- **For every player**, unlike an engine: it opens no game and shows nothing of its own. It is installed from a catalogue or a drive, as an app is, and its page says that it uses the network and receives the titles of the games whose cover the player looks for.
- **It adds a tab to the page "Cover"**, beside "USB drive", named by its title. Nothing else changes.
- **It runs only for that tab**, one process for one task, in a unit of its own: the sandbox of a game, without screen, sound or controllers, with the network of [0083](0083-the-network-of-a-program.md). It sees its own files, the request and one empty directory; neither the library nor another game's title. Neither the shell nor the compositor opens a connection.
- **The console draws everything**, so every source looks and answers to the controller the same way, and a source cannot imitate the console.
- **The game is searched by its title**, without the region and version that a file name carries. If one game answers with that very name, its pictures show at once; otherwise the player picks from the names found, or corrects the title with the on-screen keyboard. The answer is remembered for the game and the source.
- **The author's name shows** with the picture that has the focus.
- **A key, when the recipe says that its source asks for one, is the player's own.** The recipe gives the address of the page where a player finds theirs. It is entered once for the console, on the on-screen keyboard ([0035](0035-on-screen-keyboard.md)), kept in a file that only the session reads, given to the program on its standard input, never on a command line, in the environment or in a log, and forgotten from the page of the source in Settings. It goes when the recipe is removed.
- **Never by itself.** No cover is looked for during a scan, an import or a launch, and there is no button that fills the library.
- **What is chosen is copied** as an image from a drive is, under the same checks, and needs no network afterwards. The small pictures of the grid are deleted when the page closes.

### The client of SteamGridDB
The preparation tool finds covers there too, with the player's own key, for one game at a time. `bathynomos-steamgriddb` is its client, and holds a program that answers the protocol above. No image of the console holds the crate. It asks for still PNG and JPEG pictures, the square ones first, without adult pictures or jokes: there is no setting for it. It sends the key to the API alone, and fetches pictures from the site's own addresses only.

### Order
The choice from a drive, which needs no network, and the client come first. Not built yet: the recipes of type `covers`, and the preparation tool's use of the client.

## Alternatives rejected
- **SteamGridDB in the system**: every console would carry a service that few use, and another source would need another release.
- **A recipe of `type = "app"` that writes covers**: it would need the right to change the library, and each would have a page of its own to choose from.
- **A description of a web API in the recipe, without a program**: each site has its own pages, searches and keys, and the format would become a language.
- **A key of the project**, in the image or behind a server of ours: the terms forbid sharing an account, and a console must not depend on our server.
- **Covers fetched for every game without one**: that is the automated use the terms forbid.
- **Writing the chosen picture over the game's own**: there would be no way back.
- **Cropping or moving the picture**: 0021 shows a cover whole, over its own colours.

## Consequences
- The library keeps the format of the chosen cover, and for each source the game that the player meant.
- An image taken by a phone can be over the limits of 0021 and will not show. To watch in the first trials.
- Tests use images that they make, and a source of their own.

## Unverified
- That SteamGridDB sees a player's own key in a console as its site intends. If it objects, that source goes and the choice stays complete.
- The answers of its API to a valid key: the client follows its published description, and was only tried with a refused key.

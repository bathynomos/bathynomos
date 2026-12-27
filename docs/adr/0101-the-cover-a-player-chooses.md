# 0101: The cover a player chooses

Status: proposed (2026-12-27). Amends [0021](0021-game-visuals.md): a chosen cover comes before the others, and SteamGridDB is its online source.

## Context
A game has the cover of its package, or of the image beside it when it was imported ([0021](0021-game-visuals.md)). The player cannot change it afterwards, nor give one to a game that came without. The project owner wants the player to choose the picture of a game, from SteamGridDB with square pictures first, and to be able to do so without it.

[0020](0020-offline-first-and-player-engines.md) decides the order: the choice is complete offline, and the online source only adds to it.

What others do, read in their code or documentation on 2026-12-27:

| Program | How the picture is chosen |
|---|---|
| [SteamGridDB's own plugin for the Steam Deck](https://github.com/SteamGridDB/decky-steamgriddb) | "Change artwork" in the menu of a game; a grid of the site's pictures with filters; or a file of the console |
| [Heroic](https://github.com/Heroic-Games-Launcher/HeroicGamesLauncher) | A search with the title of the game, the list of games when several answer, then a grid. Each player enters a key of their own |
| [Cartridges](https://github.com/kra-mo/cartridges) | The first upright picture of the first game found, taken by itself, with the player's own key |
| [ES-DE](https://gitlab.com/es-de/emulationstation-de/-/blob/master/USERGUIDE.md) | Scrapes the whole library; its interactive mode asks which game was meant and lets the player correct the search |

### SteamGridDB
Read on its site on 2026-12-27: its [terms](https://www.steamgriddb.com/terms), dated 2019-07-31, and the page of its [API](https://www.steamgriddb.com/api/v2), version 2.10.0. The filters are those of its plugin and of a client library it lists.

- **An application may use the API.** The site documents it for that, publishes client libraries and lists open-source launchers that use it. The terms say nothing of the API. They allow "personal, non-commercial use" and forbid "any automated use of the Site, the Service or the related systems", which was written for the site and could be held against a program that asks by itself.
- **The key belongs to a person.** It comes with an account, and the terms forbid letting someone else use that account. A key shared by every console is out of the question, in the repository or in the image.
- **No limit of requests is published** on those pages. Launchers report the answer 429.
- **No credit is asked for** in the terms. The API gives the author of each picture.
- **The pictures are made by its users**, often from the art of a game. The site gives each user the right to use them, without vouching for them. Hearth can show them to the player who asked, and can neither ship nor publish any.
- **Filters**: size (squares of 512 and 1024 pixels; upright; wide), format, still or animated, adult pictures, jokes.
- **A game is found by its name**, not by a hash.

## Decision
### Choosing, without a network
- **"Cover" is an action of a game's page**, beside "Buttons", for every game and app of the library. It opens a T2 Grid of pictures, each drawn as the library will draw it.
- **The first picture is the game's own**, the one that 0021 gives it, or its plain tile. Choosing it is how the player goes back. A mark shows the picture in use, which is listed second when the drive does not hold it.
- **Then those of the USB drive**: its PNG and JPEG images, found within the limits of the scan of games. Those whose name holds the title of the game come first, then the others by name. Images inside archives are not listed. Without a drive, the page is a T4 Stage that says to connect one, with a button that takes the game's own cover back if another is in use; the images show as soon as the drive is there.
- **A applies the picture and goes back to the game's page**, which shows it large. Nothing is confirmed, since nothing is lost.
- **The checks are those of 0021.** An image that fails them is not shown.
- **The chosen picture is a copy, kept apart from the game's own**, in `/var/lib/hearth/library/chosen-covers/<game id>.<png|jpg>`, on the console even when the game is on another drive. It wins over every source of 0021. It stays when the game is imported again or updated, and is deleted with the game. The game's own cover is never written over.
- **It is the console's, not a profile's**, like the title and the library itself.

### SteamGridDB, added to it
- **A second tab, "SteamGridDB"**, beside "USB drive". It shows once the console has a network set up. Nothing else changes without it.
- **Only when the player opens it.** Hearth asks the site nothing during a scan, an import or a launch, never goes through the library to fill it, and does not suggest pictures by itself. One opening asks for the pictures of one game. A 429 is obeyed and shown as "Try again later".
- **Square pictures first**, then upright, then wide. Still PNG and JPEG only, without adult pictures or jokes, always: there is no setting for it.
- **The game is searched by its title**, without the region and version that a file name carries. If one game answers with that very name, its pictures show at once; otherwise the player picks from the names found. "Another game" corrects the search with the on-screen keyboard, for a title in another language too. The answer is remembered for the game.
- **The author's name shows** with the picture that has the focus.
- **The key is the player's own**, entered once for the console, on the on-screen keyboard ([0035](0035-on-screen-keyboard.md)) or from a phone once the console serves a page to one ([0047](0047-a-phone-as-second-screen.md)). It is stored readable by the service alone, never logged or exported, and removed from the same page.
- **A sandboxed unit asks**, over `https` only, as the downloads of [0041](0041-recipes.md) do. Neither the shell nor the compositor opens a connection. The requests carry the key and a neutral user agent.
- **What is chosen is copied** as an image from a drive is, under the same checks, and needs no network afterwards. The small pictures of the grid are deleted when the page closes.

The part without a network is delivered first, on its own.

## Alternatives rejected
- **A key of the project**, in the image or behind a server of ours: the terms forbid sharing an account, and a console must not depend on our server.
- **Covers fetched for every game without one**: that is the automated use the terms forbid.
- **[libretro-thumbnails](https://github.com/libretro-thumbnails/libretro-thumbnails) in its place**: no account and names that match those of the usual collections, but scans of boxes, hardly ever square, for the consoles alone. Its page states no licence for the pictures. It can become another tab.
- **Writing the chosen picture over the game's own**: there would be no way back.
- **Cropping or moving the picture**: 0021 shows a cover whole, over its own colours.

## Consequences
- On a very small screen, the line of actions has no room for a third round button with its name: beyond two, only the button that has the focus shows its name.
- The database gains one column, the format of the chosen cover.
- The interface follows the page of a game, which must be on `main` first; the library's part does not wait for it.
- An image taken by a phone can be over the limits of 0021 and will not show. To watch in the first trials.
- Tests use images that they make.

## Unverified
- That SteamGridDB sees a console's own key as its site intends. If it objects, the tab is removed and the choice stays complete.
- The form and the length of a key, and the exact answers of the API: no request was made to it.

# 0051: One place to add games and apps, one list of transfers

Status: accepted (2026-12-24), amended (2026-12-25: [the page of the downloads](#the-page-of-the-downloads), the tile on home and the entry of quick access; 2026-12-29: turning developer mode off removes the downloads of engines). Amends [0020](0020-offline-first-and-player-engines.md) (a transfer may say that it waits for the network), [0031](0031-games-of-several-files.md) (what comes over a network resumes by itself) and [0041](0041-recipes.md) (where the recipes of a drive are listed, when the player's files are picked, how long a download is kept). [0052](0052-bathynomos-own-apps.md) gives the page its list of BathynomOS's own apps, and [0053](0053-catalogues-for-every-player.md) its catalogues. Amended by [0056](0056-a-pointer-moved-by-the-controller.md) (an installer that asks something) and by [0070](0070-one-home-of-paired-devices.md) ("All my games" in place of a row for each console or server, with a search and a selection of the player's own games, "My devices" in place of Settings > Consoles, and the preparation tool apart from "Local sync"). Built: the page with the USB drive and the recipes that it holds, the list of BathynomOS's own apps, and the page of the downloads, over a network too. The rest is the plan of "Developer mode and polish", which "Stores", "Local sync", "Home service" and "Games of a computer" join.

## Context
Games and apps will reach the console in several ways, each designed on its own: a USB drive (Library and import), recipes from a drive or a source ([0041](0041-recipes.md), "Developer mode and polish"), PC stores ("Stores"), another console or the preparation tool ("Local sync", [#244](https://github.com/bathynomos/bathynomos/issues/244)) and a home server ("Home service", [#245](https://github.com/bathynomos/bathynomos/issues/245)). Left apart, they would give the player as many pages, as many progress bars and as many ways to pause.

The project owner expects them handled together. The engines underneath can stay separate: they have different protocols, rights and failures.

## Decision
### The page "Add"
The button "Import" of Home's system row becomes "Add" and opens one page, a list of the places something can come from:

| Row | Shown | Opens | From |
|---|---|---|---|
| Downloads | Always, first | [The page of the downloads](#the-page-of-the-downloads) | Developer mode and polish |
| USB drive | Always | [Import](../design/content.md#import), in the state the drives lead to, as today | Developer mode and polish |
| BathynomOS apps | Once the image holds a list of them | The apps of [0052](0052-bathynomos-own-apps.md) | Developer mode and polish |
| Each paired console or server, by its name, or "Another console" while none is | Always | Its games that are not here. "Another console" opens the pairing, in Settings | Local sync; Home service |
| Each store the player turned on, or "Stores" while none is | Always | Its games. "Stores" opens the page that turns one on | Stores |
| Each paired computer, paired in Settings | Once one is | Its games, which take a tile ([#309](https://github.com/bathynomos/bathynomos/issues/309)) | Games of a computer |
| Catalogues | Always | The catalogues the player added, which 0041 calls sources, each by its name, and "Add a catalogue" ([0053](0053-catalogues-for-every-player.md)) | Developer mode and polish |

- **A milestone that brings an origin adds a row**, and the page behind it. It adds no button on Home, no list of transfers and no notice of its own.
- **Origins are never mixed.** Each has its own page, under its own name. There is no list of everything, no search across them and nothing put forward, so what a stranger publishes never looks like something BathynomOS offers.
- **BathynomOS suggests no catalogue**, as 0041 says: the page "Catalogues" is empty at first, and says only that one is added by its address or from a file on a drive, and that BathynomOS checks nothing of what it offers. It names no example.
- **The page of a drive** lists its recipes after its games, and offers the `.bathynomos-source` files it holds. The notice of a drive that holds games or apps from recipes and no new game to import reads "USB drive connected · <title>", or "<n> to install", instead of "no games found".
- **Player engines** and the files imported for them stay in developer mode and its settings: they maintain an engine, and are not something to play. The download of one is an entry below. While the mode is off, no page mentions them: turning it off removes such an entry with its files, as "Remove" does. Hiding it until the mode comes back would leave files that take room and that no page shows.
- **Setting up stays in Settings**: pairing a console, turning a store on, developer mode. This page has rows that lead there and never a control ([one place per setting](../design/experience.md#principles)). Catalogues have no other place than this one.
- **What is on the console is managed where it is**: a game or an app is updated and removed from its details, in the library. There is no separate manager of apps.
- **Focus** starts on "Downloads" while something comes to the console, unless a drive with new games is connected and none is being copied from, and otherwise on "USB drive". The first boot and Settings > Games > "Import games" keep their own way in, straight to the import.

Whatever the origin, what arrives goes through the checks of a USB import and the same moves into the library, and appears on home once it is whole. The games of a paired computer are the exception: nothing of them is copied.

### The list of transfers
Everything the player asked to bring to the console, or to send to another one, is one entry of one list, whatever carries it. An entry has a cover, a title, where it comes from, a size, how much is done and one of these states:

| State | What the player reads | Actions |
|---|---|---|
| Waiting for its turn | "Waiting" | Do this one first, Remove |
| Waiting for its origin | "Waiting for <console>", "Waiting for the network" | Remove |
| Copying | Percentage, size, speed and the time left | Pause for a network it can go on from; Remove |
| Paused by the player | "Paused" | Resume, Remove |
| Installing | "Installing", with a bar if the work tells one | Remove |
| Needs the player | One sentence that says what for | Its action, Remove |
| Failed | The reason, in the words of the import | Try again, Remove |

- **One owner.** The shell keeps the list, in the library's database, so it survives a restart. What carries an entry, whether the import, the download of a recipe, `bathynomos-sync` or a store's service, tells its size, its progress, its state and whether it can resume, and obeys pause, resume and stop. That is the whole contract between the list and an origin. A store whose client cannot be told to pause shows no such action (unverified for each store until its ADR).
- **One from a drive and one from a network at a time**, side by side, the others in the order they were asked, unless the player puts one first. Only an entry that is copying or installing holds the turn: one that is paused, waits for its origin, needs the player or failed gives it to the next. The two go together because a drive is to be unplugged soon, and must not wait for a download of hours. An import of several games is one entry and opens the state "Copy" it has today; an installer that asks something leaves it for an entry of its own ([0056](0056-a-pointer-moved-by-the-controller.md)).
- **The room is counted once.** An entry is accepted only if it fits, with what the others have still to write and the 512 MB kept free, the downloads of a recipe and what they unpack included.
- **What was asked goes on by itself.** An entry from a network resumes when its origin comes back, after a cut, a sleep or a restart, without a question. It starts nothing that the player did not ask for. A copy from a drive keeps the rules of 0031 whole, and is stopped, never paused: a removed drive ends the entry, one copy at most is kept, and importing again goes on from it.
- **Partial files from a network belong to their entry.** They are deleted when it is removed, stopped or done, and no longer when another installation starts. One that failed keeps them for "Try again". "Remove" asks first once something was copied.
- **An origin that goes away**, a console that is no longer paired, a store turned off or a catalogue removed, takes its entries and their files with it, and the dialog that does it says so.
- **It tells of the network only here.** 0020 says that nothing waits for a network or speaks of its absence. An entry the player opened the list to see is the exception: it says why it does not move. No notice does, and NetworkManager announces the connection, so nothing polls.
- **The player is asked at the start.** A recipe that needs the player's files asks for them before the download, not after it as in 0041, and copies those of a drive first. The rest then goes on alone. If the preparation refuses them, the entry "needs the player", with one notice.
- **Notices.** One when an entry ends, in the words of the import, and one when it fails or needs the player; none for a start or a pause. They follow the [rules](../design/feedback.md#notice-rules) of every notice during a game.
- **Play comes first.** Transfers have a low priority for the processor and the disk. Those of a network wait while a program that uses the network is in front.
- **Power.** A copy from a drive blocks sleep and power off, as today. A transfer from a network blocks neither: the player's sleep, restart or power off interrupts it at once, and it goes on later, or starts over if it cannot resume. [Writes in progress](../design/navigation.md#system-events) gains this distinction with "Developer mode and polish". The sleep timer waits while one receives data and the console is not on its battery, and dimming goes on as usual. "Installing" starts over after a cut and holds back only the sleep timer, since only a whole game or app is moved into the library.

### The page of the downloads
A player who waits for a game of 40 GB wants to know how long it takes, and to have it before the others. The list has a page of its own for that, as on other consoles, called "Downloads" whatever carries an entry, since that is the word players know; what comes from a drive says "Copying".

- **Four groups, in this order:** what needs the player, what is under way, what comes next, and the last ten games and apps that came. The last group is read from the library, by date added: nothing else keeps a history. A starts one of them.
- **A does the likeliest thing at once**: pause, resume, try again, free up space, put first. ≡ opens the rest, with "Pause all" and "Resume all".
- **Putting one first** gives it the turn of the one that copies over the same network, which goes on after it. The order is kept with the list. A copy from a drive is never interrupted for another.
- **The speed of the last minute** is drawn beside the entry that has the focus. It is measured by the shell from the progress that every origin tells already, only for what copies, and nothing is kept of it. The time left shows once five seconds of speed are known.
- **What lacked room goes on by itself** once enough is removed for it. The entry says how much is free, and leads to the games on the console.
- **On home**, the first two games that come and are not in the library have a tile after the first game, with a bar. It leads to the page. One that is paused, failed or needs the player has none, since the row is not where that is solved.
- **In quick access**, an entry shows until everything ended, with the share that is done. It goes home first, so a game is suspended, never hidden.
- **A limit of speed, and what a download does during a game**, come with the first origin that downloads: no entry comes over a network before that.

**Not in the list:** saves, which are exchanged without a word (#244), and the update of the system, which has [its own stage](../design/lifecycle.md#update).

## Alternatives rejected
- **A store front**, with covers of everything the console could get: it mixes what BathynomOS made, what a store sells and what a stranger published, and needs a network to be anything but empty.
- **A page for each origin**, reached from its own button or from Settings: the player would have to know where something comes from before looking for it, and Home would gain a button with each milestone.
- **Recipes of a drive beside those of the sources**, as 0041 had it: the player who plugs in a drive looks for what it holds in one place.
- **Nothing of a transfer on home nor in quick access**, as this record had it first: the player had to open two pages to know whether tonight's game would be there.
- **A history of the transfers**, kept apart: the library knows what came and when.
- **One engine for all transfers**: a drive, a web server, a paired console and a store share nothing but what the list shows.

## Consequences
- "Developer mode and polish" builds the page, the list and its table in the database, with the import and the downloads of recipes as its first two carriers. The states, texts and the navigation graph are written with it, from the tables above.
- Import takes one more press than today, to choose the drive.
- "Local sync" keeps Settings > Consoles for pairing and players; the games of a paired console are listed here, and "Send to <console>" stays in a game's details. What another device sends arrives as an entry.
- To prove in the scenario of "Developer mode and polish": a download paused and resumed, one cut by a restart that goes on by itself, an import from a drive during a download, and an entry that waits for a network without a notice.

## What would change it
An origin that cannot tell its progress or be stopped.

# 0106: The home service has an app, and keeps books

Status: accepted (2026-12-30), built in part. Amends:
- [0070](0070-one-home-of-paired-devices.md): the home service adds applications, for itself alone, and shows them itself; it lets those that a person chose see and choose saves, so the rights there no longer follow from the kind alone; it keeps books and the places in them;
- [0085](0085-the-home-service.md): the service pairs with applications while it is in a home, has a page for browsers, off until its owner sets a password, takes a choice between saves from the app, and makes covers and pages smaller;
- [0091](0091-the-preparation-tool.md): its window is that of the home service, where preparing games is one task, which still needs neither the service nor a network. A computer may see saves, on the service and if it manages.

## Context
The home service keeps saves and games, and only consoles see them. Whoever runs it has a terminal on its machine and nothing else: no way to see from a computer or a phone what it holds, add a game or bring back a save. The preparation tool was to have a window of its own, for the same games and the same devices.

Books have no keeper here. BathynomOS Reader and BathynomOS Paper read them from the servers of others, each with its own idea of a library, and correcting a title or an author is done there.

The project owner decided that this is one product: the service is the back end, and one app, on a computer, on a phone and in a browser, is its window.

## Decision

### Who may do what
What a device may do on the service is a list that **the service keeps, for itself alone**. Nothing changes between consoles, nor in what a console tells an application: still nothing of players, saves or games.

| On the service | Console | Application | Application that manages | Browser, with the password |
|---|---|---|---|---|
| Read books, tell a place in them, send books | by an app of its own | yes | yes | yes |
| Correct books; remove those of the service's own directory | | | yes | yes |
| See games; add and remove those of the service's own directory | as today | | yes | yes |
| See the saves, choose between two, go back to an earlier one | as today | | yes | yes |
| See the devices | as today | | yes | yes |
| Add and remove applications | | | yes | if the owner trusts the network |
| Let an application manage | | | yes | |
| Remove a console, for the whole home | as today | | | |

- **Managing is given device by device, and never comes with the pairing.** The first one is allowed at the terminal of the service, the next ones there or on a device that manages. It can be taken back the same way.
- **The service adds applications itself**, when it is asked for one and not for a console, with the six digits of [0093](0093-the-protocol-between-devices.md), shown by the terminal, by a device that manages, or by the page for browsers if the owner trusts the network. Consoles take no entry that the service signed, as today, so it lets nobody near them. A home of an e-reader, a phone and the service, without a console, so works.
- **These applications are listed by the service**, in the app and in `bathynomos-home devices`, not in "My devices" of a console, which has nothing to do with them. Every device that manages is told when another is allowed to.
- **It tells an application of no other device**, unlike a console (0070).
- **An application takes nobody out of the home**: when it forgets the service, the service keeps its home, and lists the application until it is removed.
- **A service that leaves its home forgets them too**, with what they were allowed: its keys are new, and they pair again.
- **It adds no console to a home that has one**, and removes none from the app: such a removal holds everywhere and for ever, so it stays on a console and at the terminal.
- **What the app removes waits 30 days** in `<data>/removed/` and can be brought back. It leaves sooner only when a save needs the room.
- **The app is never needed.** What it does with saves and consoles, a console does with a controller; the first pairing alone needs the terminal, as before.

### Saves, seen from the app
- **The app gets what tells one save from another**: the player, the game, the console, the date, the time played. Never the content.
- **A choice is a new revision that comes from those that the person saw**, by the rules of [0046](0046-saves-and-profiles-across-consoles.md), and what was not chosen stays in the history. The request names them; if another save came meanwhile, it is refused and the app shows them all. The service so settles nothing by itself. Two choices made apart are two saves side by side again, which is what 0046 expects.
- **The new record says that the service made it**, with the play time of the save chosen.
- **What the app cannot choose is left to a console**, and it says so: a save that changed together with that of another game, one that is damaged, and a deletion that waits beside a save.
- **Nothing is deleted from the app.** That stays on a console.

### Two doors, one back end
- **The link of the home** (0093) for the applications: encrypted, with the keys of the pairing. The requests about books and managing are added to it; an older device answers that it does not know them.
- **A page for browsers**, since a browser can neither hold such a key nor speak this protocol. It has a port of its own, closed until the owner sets a password with `bathynomos-home password`, and closed again when it is removed.
  - It answers the same addresses as the rest of the service, and only a request that names one of them, a name of the machine or one that the owner gave, so that a site elsewhere cannot reach it through the browser.
  - The password is kept as an Argon2id digest, wrong ones slow the next, and a session is a random cookie that scripts cannot read. Each change also checks where it comes from (`Origin`), since cookies are shared by all the ports of a machine. A new password ends every session.
  - **It is plain HTTP**, like the media servers of a home: no authority vouches for an address of a local network, and a warning to dismiss teaches the wrong thing. Whoever listens on that network can read the password. The documentation says so, and that a private tunnel or a proxy with a certificate closes this. That is why the page shows the devices and changes none, unless the owner trusts the network. Behind a proxy on the same machine, every browser has one address: a wrong password then slows them all.
  - **"Trust the local network"** is an advanced option, off at first. With it, the page adds and removes applications too. It is turned on and off with `bathynomos-home trust-network`, or on a device that manages, never on the page, and one sentence says there what it risks: whoever listens on the network can add a device that reads the books. Such a device stays when the option is turned off, and is removed like any other. The page never lets a device manage, so what is learned by listening never becomes a lasting right over the saves.
  - **A book is not trusted there.** An EPUB is made of web pages: what is shown of it is cleaned, in a frame without scripts and of no origin, and the page loads nothing from elsewhere.
- **Both call the same functions**, which check the rights. Neither holds a rule of its own.
- **The window looks like the system it runs on.** With what it is written is for its own record.

### Books
- **Where they come from**: a directory that the owner names (`--books`), read and never written, as that of games; and those sent to the service, which it keeps in `<data>/books/<author>/<series or title>/`, under the names they came with.
- **A book file is never changed or renamed.** What a person corrects goes in a sheet; the rest comes from the file, then from its name.
- **The sheet is a whole description in a format that others read**: OPF for a novel, ComicInfo.xml for a comic or a manga. `home.db` says which fields a person corrected; without it, all of them count as corrected, so that none is lost.
- **Where it lies**: beside a book that the service keeps, under the name of the book. For one of the named directory, in `<data>/sheets/`, under the id of the book, until the owner hands the directory over; the service then writes the sheets beside the books, and still nothing in them. A sheet of another program is read and never replaced: that of the service then stays in `<data>/sheets/`.
- **The id of a book is the digest of its size, its first 64 KiB and its last 256 KiB**, as it was when the service first saw it. The book, its sheet and its places so survive being moved or renamed, and a library of terabytes is known without being read whole. EPUB and CBZ end with the list of all they hold and its checksums, which fits there for more than 2,000 pages, so two that differ inside differ there.
  - A file that changed in its place, such as one that another program completed, stays the same book.
  - Two files with the same digest are one book with two paths. One that is sent is compared whole before it is set aside as already there. If it differs, its id is the digest of all of it.
- **Room**: books, covers and what is being received leave the same 1 GB free as games, so that saves always fit (0085).
- **Formats**: EPUB, CBZ, CBR and PDF, those that Reader reads.
- **Drawing the pages of a PDF** stays with the program that shows them, for now: the service gives the file. The page for browsers uses the viewer of the browser.
- **One reader of books**: what reads names, archives, ComicInfo.xml and OPF leaves BathynomOS Reader for a crate of this repository, `bathynomos-book-files`, which Reader and Paper then take from here, as `bathynomos-game-files` serves the console and the preparation tool.
- **What strangers made is read by a process that can only read it.** Like the one that reads compressed discs ([0018](0018-game-library.md)), it is given the open file and a pipe, has limits of memory and time, then gives up all the rest (seccomp): no other file, no network, no new process. Where that is refused, the service keeps no book, and says why.
- **That process also makes covers small**, and pages no larger than the screen that asks. A cover is made when it is first asked for, one at a time, and kept in `<data>/book-covers/` under the digest of its file until that file is another; it is made again if lost. It is the picture that a novel names, or the first page of a comic; a PDF has none, since nothing draws its pages here. Pages are not kept.
- **The index is made again from the files and the sheets** if it is lost. Places are not: they are in `home.db`, and in the backup.

### Books over the link
- **The list comes in parts of about 1 MiB**, each of whole series, with a version: an application that has this version is told so and gets nothing again, and one that sees it change between two parts begins again. What only the page of a book shows, such as its summary, is asked for apart.
- **A file is asked for by its digest and a range of bytes**, so that a cut download goes on where it stopped, and a page of a comic is read without the rest. One that changes while it is sent does not arrive whole, and it is given to nobody until it is looked at again. A PDF or a CBR of which only the middle changed, at the same size, keeps its digest: whoever has it, or a part of it, does not hear of it.
- **A cover is asked for by the digest of its file too**, and comes as a JPEG of 480 by 720 points at most. An application that keeps it never asks again. One whose turn to be made does not come within 5 seconds, or that takes more than 15, is to be asked for again later, so that a slow book holds up no other.

### Places
- **A place belongs to a reader and a book.** The readers are the players of the home. A home without a console has none, so one of the service's own stands in, whom no console hears of. The first player who comes alone, or who is chosen for a device where it stood in, takes over its places and its devices. Other readers can be added there later.
- **Each device reads for one reader**, chosen where it is allowed, and by itself when there is only one; a browser asks as it signs in. A device keeps its reader when others come. When it changes reader, its places stay with the former one: each choice has a number, which the device gives with a place, so that one that was kept for the former reader is refused. When two players turn out to be one, nobody is there to ask, so the further place in each book stays.
- **No clock decides.** The service gives each place with a version. A device sends its place with the version that it was told last. If the service still has that one, the new place takes its position. If not, both moved, and the device gets that of the service and asks its reader, as 0070 says. A device sends it when its reader rests or leaves the book, since the service writes it on its disk each time. The other devices are not told: they ask when they open a book, and get nothing again if no place changed.
- **A place is what the format allows**: the page, or the part of a novel and the position in it, with how much of the book is before it, and whether it is finished.

### Other servers
- **They go on working in Reader and Paper.** The rule of 0070 stands: nothing that a media server keeps is kept twice for good.
- **Leaving one is a copy that a person asks for**: what was read, the places, the corrections, the collections. It only reads from that server, over the same files, and can be done again. Books are matched by path and size.

### The Internet
**The service still opens no connection to it.** Completing a sheet from an online catalogue is a button of the app, which asks only when it is pressed, and sends the service what the person kept.

## Alternatives rejected
- **Each change asked on the page confirmed on another device**, or a certificate brought by the owner to do without it: safe, but too much to build and to explain for something done a few times, which the terminal and the apps already do.
- **Letting every application see the saves**: a tablet that is lent would show who plays what.
- **Managing as a kind of device in the list of the home**: consoles would have to know it and agree on it, for a right that only the service honours.
- **HTTP for the applications too**, as media servers do: one door less, but their keys and places would cross the network in clear when the pairing already gives them an encrypted link.
- **A certificate made by the service**: a warning in every browser, learned and dismissed.
- **Corrections written in the books**: a backup would copy them again, a file shared elsewhere would break, and the original would be gone.
- **Corrections in the database alone**: no other program could read them, and they would be lost with it.
- **The digest of the whole file as the name of a book**: hours of reading before a large library shows, on a disk that others use.
- **An existing server of books as the base**: another program to install and to keep up, whose accounts and rights know nothing of the home.

## Consequences
- The service decodes pictures, which 0085 avoided: the process above bounds what a hostile one can do.
- 0085 rejected a page as a second interface with its own password. It is now wanted, so the password and the port are its price, paid only by those who set one.
- Whoever has a device that manages, or the password, can bring back an old save of any player. The one it replaced stays in the history.
- Reader has the code of `bathynomos-book-files` twice until it takes it from here. No change is made to its copy meanwhile.

## Order
1. `bathynomos-book-files`, then the index, the sheets and the places in the service.
2. Rights of the applications, and the requests about books over the link; Reader and Paper use them.
3. The page for browsers, with books first.
4. Copying from another server.
5. Games, saves and devices in the page, then the apps of computers and phones.

## To check
- The time and memory of the first look at a library of several thousand books on a small board.
- That the link builds and holds on a 32-bit ARM e-reader.
- That seccomp is allowed in the containers of the common systems of a NAS.
- That sheets beside the books do not disturb the servers that read the same directory.

## What would change it
Browsers that accept the key of a device on a local network without a warning; books whose format puts no list at its end and that share both ends.

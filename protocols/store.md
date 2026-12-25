# The program of a store

A store is a recipe of the type `store`: a program without a window that knows
one store of games, its account, its list, its downloads and its saves
([ADR 0063](../docs/adr/0063-stores-installed-apart.md)). `hearth-library` asks
it and checks what it answers, `hearth-games` runs it, and `hearth-native` is
the first process of its unit. `hearth-test-store` is one made for the tests.

## A request

Each request starts the program once.

- It reads **one JSON object** on its standard input, up to the end:
  `request`, the name of the request, `language`, a code such as `fr`, and what
  the request takes.
- It answers with **JSON objects, one per line**, on its standard output. The
  last has `done`, an object with the result, or `error`, one of the
  [failures](#failures). Hearth reads nothing after it.
- Its standard error goes to the journal. No secret goes there: neither a
  session, nor a code, nor an address that holds one.

A line has 16 MiB at most. A line that is not such an object, an end without a
last line, or a result that breaks the [rules](#what-hearth-checks) is the
failure `unexpected`. The exit status says nothing. A key that Hearth does not
know is ignored, and so must be one that the program does not know in a request.

Hearth runs at most two requests of a store at once: an `install`, and one of
the others, called short.

Hearth ends a request that fills the storage down to its reserve. When it is full
before, `install` and `fetch-save` are not asked, and the others are.

**It can end at any time.** Hearth ends the program with SIGKILL, and a power cut
does the same: a pause of an `install` ends it, and the same request goes on later. What
the program keeps has to be right after any of these.

**It has a time.** Hearth ends `fetch-save` and `send-save` after 10 minutes and any other
short request after 2, and takes it for the failure `network`. An `install` lasts as long as
it needs.

## What it finds

| Place | Holds |
|---|---|
| `/run/hearth/program` | The program, read-only. It starts there. |
| `/run/hearth/home` | Its home directory, as the recipe gives it, read-only. |
| `/run/hearth/state`, also in `HEARTH_STORE_STATE` | The directory of the store, read-write, the only one that stays from one request to the next: its session, and what it needs offline. |
| `/run/hearth/request` | The directory of this request, read-write. The paths of a request are in it. |
| `XDG_CACHE_HOME` | A directory in memory, gone with the request. |

It has the [sandbox](engine-manifest.md#sandbox) of a recipe with a network, and
the libraries that [recipes](recipe.md#what-a-program-finds) can count on. It
sees no game but that of the request, no save but that of the request, no drive
and no device. When the network cannot be joined it runs all the same, and finds
none.

## The requests

`game` is the name of a game at the store, as `list` gave it.

| `request` | Takes | Result |
|---|---|---|
| `sign-in` | `code`, what the page that signs in gave | `account`, the number of the account, and `name`, that of the player there |
| `sign-out` | | Nothing. The session is forgotten, also without a network |
| `renew` | | Nothing. The session is a new one |
| `list` | `installed`, the games that are on the console | `games`, those of the account |
| `install` | `game`, `directory`, `record` | [What was installed](#installing) |
| `token` | `token`, as the `install` gave it, and `proof`, the path of a file to write for a game that wants a proof | `arguments`, what a start with the network adds |
| `save-state` | `game` | `save`, a name for the save that the store holds, or null, and optionally `written`, when it was, in seconds since 1970 |
| `fetch-save` | `game`, `save`, `directory`, which is empty | `save`, the name of what was written there |
| `send-save` | `game`, `directory` | `save`, the name of what the store holds from now on, or null when there was nothing to send |

A store that has no use for `token`, or keeps no saves, answers
`unknown-request`.

### The session
A short request renews the session when it is about to end. An `install` never
does, since a short one may run beside it. When a request fails with
`expired`, Hearth sends `renew`, then the same request again. It gives up on an
`install` that, twice in a row, has no less left to download than the time before.

### The list
Each of the `games` has:

| Key | Meaning |
|---|---|
| `id`, `title` | Its name at the store, and the one people read. |
| `version` | What the store publishes now; it only tells one version from another, by the same name as the `version` that `install` answers. Null when the store does not say. The program looks for those in `installed` at least. |
| `cover` | An `https` address of its cover, or null. |
| `playable` | `false` for one that has no version for Windows. |
| `other_store` | The name of another store, for a game that needs the program of that one. |
| `add_ons` | What the account owns beside it: each an `id`, a `title` and a `version`. |

All but `id` and `title` may be left out.

### Installing
`install` brings `directory` to the current version, from whatever it holds: nothing,
an older version, or what an `install` that was ended left. `record` is a file
beside it that only the program writes, which says what the directory holds.
Without it, every file is read and checked.

For an update, `directory` shows the files of the game that the console has, which
stay as they are: only what the program changes there is written, apart. It
can replace, remove or add any file. A change to a part of one costs a copy of all of it.

Before it writes more than 64 MiB, the program says once what is left to do:

```json
{"download": 1200000, "written": 5000000, "installed": 9000000}
```

These are the bytes to download, those to write in `directory`, and those that the
game takes in the end. While it works it says how far it is, at most a few times
a second, from 0 to 1 of what was left:

```json
{"progress": 0.25}
```

Hearth ends an `install` that writes more than it said. A `directory` keeps the version that it holds
whole until every file of the new one is written and checked.

| Key | Meaning |
|---|---|
| `version` | As in the list. |
| `program` | The path in `directory` of what starts the game, spelled as on the disk. Null when the store does not say. |
| `arguments`, `working_directory` | Optional. Its arguments, and the path of the directory it starts in. They say nothing without a `program`. |
| `needs` | Optional. The programs in `directory` that install what the game needs, such as a library of Windows: each a `program` and its `arguments`. Hearth does not run them yet, and says so in the journal. |
| `add_ons` | Optional. As in the list, with `installed`. |
| `saves` | Optional. The folders of its saves, by a name of the store's: each a `path`, `in` the `game` or in the directory of its Windows `user`. The path `.` is the whole directory of the game. |
| `offline_arguments` | Optional. What a start without the network adds. |
| `token` | Optional. An object to give back in the request `token`, for a game that takes arguments with the network: those of that answer then take the place of `offline_arguments`. |

In both kinds of arguments, `{player}` stands for the name of the profile,
`{language}` for the code of its language, and `{proof}` for the path of the
proof as the game sees it.

### Saves
In the `directory` of a save there is one folder for each name in `saves`. A name
that `save-state` gives says what the save holds: the same name, the same save.
`fetch-save` fails with `changed` when the store no longer holds the one it is
asked for. A folder that is empty, or not there, deletes nothing at the store.
`written` is only shown to the player who has to choose between two saves.

## Failures

| `error` | Meaning |
|---|---|
| `network` | The store does not answer, after a few tries. |
| `expired` | The session has ended, and `renew` may give another. |
| `signed-out` | There is no session, or the store wants the player to sign in again. |
| `refused` | The store refuses this, whatever the session. |
| `missing` | The store does not have what it should. |
| `not-owned` | The account does not own the game. |
| `not-released` | The game cannot be downloaded yet. |
| `other-store` | It needs the program of another store. |
| `other-engine` | Another engine of Hearth's runs it, such as a game for DOS. |
| `no-saves` | The store keeps no saves of this game. |
| `changed` | The store holds another save. |
| `damaged` | What came is not what the store describes, also after other tries. |
| `no-room` | The storage is full. |
| `unknown-request` | The program has no such request. |
| `unexpected` | Anything else, which the journal tells. |

One that Hearth does not know is `unexpected`.

## What Hearth checks

- A name of the store's, such as an `id`, a `version` or that of a save, has 1 to
  200 characters that show. A list has 20,000 games at most, and a game 2,000
  add-ons. One that breaks a rule is left out of the list, and the others stay.
- Titles are cleaned and cut as those of a game that comes from a drive.
- A path is relative, of plain names with `/` between them. Those of `program`,
  `needs` and `working_directory` lead to something in the directory, and through
  no link.
- There are 256 arguments at most, 32 KiB in all, without control characters. A
  game has at most 32 programs in `needs` and 32 folders in `saves`, and its
  `token` takes at most 4096 bytes.
- The `directory` of an `install` is still a directory, the proof of a `token` a
  file of 1 MiB at most, and a save of files and directories alone, which has a
  file, and no folder but those of its game.
- The files are then checked as those of any game that comes to the console.

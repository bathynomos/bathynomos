# Sources of covers

A source of covers is a program, brought by a [recipe](recipe.md) of
`type = "covers"`, that finds pictures for a game where players share them
([ADR 0101](../docs/adr/0101-the-cover-a-player-chooses.md)). The console starts
it while the player chooses a cover, and never otherwise. The crate
`bathynomos-cover-source` has the messages. The console does not ask any yet.

## One process for one task

The console starts the program, writes one request in JSON on its standard
input and closes it. The program writes its answers on its standard output, each
a JSON object on a line of its own, as soon as it has it. The last one is `end`.
Standard error goes to the journal: the program writes neither the key nor the
title of a game there.

```json
{"key":"…","directory":"/run/covers","task":{"search":{"title":"Night Orchard"}}}
```

| Key | Meaning |
|---|---|
| `key` | The player's own key for the source, when its recipe asks for one and the player gave it. |
| `directory` | An empty directory where the program writes pictures. Nothing else that it writes is kept. |
| `task` | One of the three below. |

| Task | Answers before `end` |
|---|---|
| `{"search":{"title":…}}` | One `game` for each game that may be this one, the likeliest first. |
| `{"list":{"game":<id>}}` | One `cover` for each picture of this game, the best for a square tile first, then one `preview` for each small picture, in any order. |
| `{"fetch":{"cover":<id>}}` | One `picture`. |

| Answer | Meaning |
|---|---|
| `{"game":{"id":…,"title":…,"year":…}}` | `year` is optional. |
| `{"cover":{"id":…,"author":…}}` | `author`, optional, is who shared the picture. |
| `{"preview":{"cover":<id>,"file":…}}` | A small picture of this cover is whole in the directory, under this name. |
| `{"picture":{"file":…}}` | The same for the cover itself. |
| `{"end":…}` | `done`, also when there is nothing to find; `unreachable`; `busy`, when the source asks to be left alone for a while or fails; `key`, when it is missing or refused. |

An `id` is a string that only the source understands. The console gives it back as it
was, and keeps that of the game that the player chose.

## What the console checks

The program is a stranger's. The console takes at most 50 games and 50 covers, an
id or an address of 1,024 bytes, and a name of 200 characters. A file is a plain name in the
directory, neither a link nor a path, and a picture passes
[the checks of every cover](../docs/adr/0021-game-visuals.md#decision) before it is shown. What
fails them is left out. A line that is not an answer, or an output that stops before `end`, counts as
`unreachable`.

The console ends the program when the player leaves the page, or after 2
minutes.

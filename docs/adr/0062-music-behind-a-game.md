# 0062: Music goes on behind a game, from an app without a window

Status: accepted, amended (2026-12-25: [what the implementation settled](#what-the-implementation-settled)). Built. Amends [0041](0041-recipes.md), under which one program is open at a time, HOME pauses every app and nothing plays behind home.

## Context

The milestone "Music" wants music that goes on behind a game and behind home, controlled from quick access. The player's music is on a USB drive or on a server at home, and an [app of the project](0052-hearths-own-apps.md) plays it.

Under 0041 an app is frozen by HOME, and a game and an app cannot both be open. The reason is memory, which small consoles lack. It holds for two large programs, and less for one that only decodes sound.

On the PS5, music goes on behind a game, and a card of the menu that opens over it skips a song, pauses and sets the volume ([Spotify's help](https://support.spotify.com/us/article/spotify-on-playstation/)).

## Decision

### What an app declares

A recipe of `type = "app"` can have `background = true`: its sound is worth hearing without its window. It is refused for a game or an engine. The dialog of an installation says that the app can go on behind games.

### One program in front, one app behind

- **HOME hides such an app instead of pausing it, while it plays.** Its window leaves the screen and its unit is not frozen. Its tile has the badge "Playing" in place of "Paused".
- **When it does not play, it is frozen**, by HOME as any app is, or 30 s after its music was paused behind something else. Music that is paused costs nothing to a game. "Play" in quick access thaws it.
- **It lets go of the controllers.** A game reads the controllers directly, and so does an app: one that is not frozen would act on the presses meant for the game. The app closes them when it is told `background`, and Hearth [makes sure of it](#what-the-implementation-settled).
- **It opens beside a game or another app**, and they open beside it. The player leaves a game with HOME, opens the music, chooses, and goes back to the game, which stayed paused. No dialog asks to close either. For any two other programs the rule of 0041 stands.
- **One such app at most.** Opening another such app closes the first, which has no progress to lose, without a question.
- **It belongs to the current profile**, as every open program does ([0029](0029-player-profiles.md)): changing profile closes it, with the confirmation of any close.
- **Sound that is watched comes first.** While another app keeps the console awake, which is how one says that a film plays, the music is paused. It does not start again by itself, and quick access shows it paused.
- **When it ends by itself, the music stops**, and home says so once the player is there. A drive taken out stops the music without a notice: the app says so when it is opened.
- **Turning the console off** tells both programs, then closes both.
- **A shell that restarts** adopts one game and one such app, where it adopts a single program today, and gets the state of the app again from `hearth-native`.

### The game comes first

- **The memory of the app is bounded** by its unit: `MemoryHigh=` while it is behind, and `MemoryMax=` always. The implementation measures the app and sets both values.
- **When memory runs out, the kernel is told to take the app before the game**, with a higher `OOMScoreAdjust=`.
- **An app behind draws nothing**: a hidden window gets no frame callback, and the app stops drawing when it is told `background`.

### What passes between the app and Hearth

The app uses the socket `HEARTH_APP` of 0041, still one line of text for each message.

| From the app | Meaning |
|---|---|
| `media-control` | It takes the orders below. Sent once connected, as `pause-notice` is |
| `media-state playing`, `paused` or `stopped` | What it does now |
| `media-title <text>`, `media-artist <text>` | What plays, for quick access |
| `media-cover <path>` | A picture in the app's own files, or nothing for none |

| To the app | Meaning |
|---|---|
| `media play`, `pause`, `next`, `previous` | What the player asked in quick access |
| `background`, `foreground` | Its window has left the screen, or is back. It lets go of the controllers, and of what it only draws with |

- `hearth-native` passes them on through a second interface on its control socket, beside `org.hearth.Game1`. That one keeps its methods; its documentation, which says that a program is never hidden while it runs, gains this exception.
- **The texts and the picture are not trusted.** A text is shown as plain text, without control nor bidirectional characters, cut at 200 characters. `hearth-native` opens the picture inside the sandbox and passes a descriptor, and the shell reads it with the bounds it has for the covers of games.
- **The state is a promise of the app.** One that says `playing` in silence would stay awake behind a game. So the shell takes the app for paused after 30 s without a running stream, as PipeWire tells it.

### Quick access

While such an app is behind, a group of its own follows the levels:

- **A row with the cover, the title and the artist.** A pauses or plays, and left and right go to the previous or next song.
- **A level row, "Music"**, in 5 % steps, for the music alone. The shell remembers it. It is the only place of this setting, an exception in the table of principle 6 of `experience.md`.
- **"Close <title of the app>"**, beside "Close game".

Quick access has it over a game and on home, and not over the app itself, which has its own controls. A new song shows no notice over a game.

### Dimming and sleep

- **The idle timers of the screen run**, and the screen turns off as usual while music plays on home.
- **Music that plays delays sleep**, for four hours without a press at most, the bound of 0041 for a film. Once it stops, the delay of sleep starts anew. "Sleep" and the power key act at once, and the app gets its notice of a pause first. After a wake the music stays paused.

### What the implementation settled

- **The controllers are not revoked: an app that keeps one does not go behind.** `hearth-native`, the first process of the unit, covers `/dev/input` with an empty directory in the namespace of the app, tells it `background`, then looks in `/proc/<pid>/task/<tid>/fd` of every process for input devices. It answers once there is none. After a second it uncovers the directory, tells the app `foreground` and refuses, and the shell freezes the app as any other.
  - It has the right to look: it is in the same user namespace as the app, with the capabilities that the app lost when it was executed. The exception is a process that is not dumpable, whose files belong to nobody it knows. That one counts as holding a controller.
  - SDL keeps watching the real directory under the cover. It loses no controller it knew, but cannot open one connected meanwhile, and does not look again. So the app starts its subsystem of gamepads anew at `foreground` ([recipe](../../protocols/recipe.md#an-app-that-goes-on-behind-another-program)).
  - What it does not catch: an app that hides a device on purpose, in a message between two sockets or in a mount namespace made before the cover. It would hear the presses of a game, which it hears anyway when it is in front.
- **An app that has not sent `media-control` does not go behind either**: nothing could tell it to let go.
- **The memory**: `MemoryMax=1G`, `MemoryHigh=512M` while it is behind, `OOMScoreAdjust=1000`. No music app exists to be measured yet. They are estimates, to be set again with the one of the project.
- **A cover is opened below `/run/hearth` only**, when the shell asks, with `openat2` and through no link that leaves it. That holds everything the app has of its own, and the drives.
- **What an app says without end is followed at a pace**: `hearth-native` announces it ten times a second at most, and so does the shell for its interface, for the level it puts back and for whether the app is heard. A cover that takes over half a second to read is shown later, and holds up nothing.
- **The shell sets the level itself**, on the streams of the app in PipeWire, and the app is told nothing of it. PipeWire keeps the process it saw on the socket of each client, whose cgroup is the unit. A stream at half the level was recorded at an eighth, as the scale of the volume wants, and the level comes back when the program changes it. WirePlumber no longer restores the volume of streams, which went against it.
- **A song held by a film is greyed in quick access**, and cannot be started again before the film ends.
- **An app that does not stop when closed is killed**: it has nothing to lose, and could not be resumed.

## Risks

- **The controllers.** Unverified on a console. The scenario of the milestone, still to be written, is to check that a press in the game changes nothing in the music.
- **The level is measured on a graph without a unit of systemd.** Unverified: the same on a console. A client that has PipeWire convert nothing would ignore it.
- **Two musics at once.** Hearth cannot silence the music of a game alone. Some games can in their own settings.
- **A game that needs all the memory** is only protected by the bounds above. Unverified on a machine with 4 GB.

## Alternatives rejected

- **A player inside the shell**: a decoder of untrusted files and a client for servers in the process that draws home. A crash in a file would take the interface with it.
- **A service apart from the app**, which only plays: two programs to install, update and match, and a protocol between them, to save the memory of a hidden window. The app can let go of that memory itself.
- **MPRIS**, the usual D-Bus interface for players: the sandbox gives programs no bus, and opening one to pass four words would be a larger door than a socket that exists.
- **Any app may go on behind**: a film would go on without its picture, and any program would use the battery behind a game.
- **No level for the music**: with a single level, music covers the sounds of the game or is not heard.

## Consequences

- 0041: "One program at a time" and "Paused by HOME" have this exception, and so do the socket and the format of a recipe.
- `experience.md`, `navigation.md` and `lifecycle.md` change with the implementation, in "Music". The new key raises the `format` of recipes.
- Hearth's music app is on Hearth's own list. It shares a repository with the other apps of the project, where [0052](0052-hearths-own-apps.md) says that each has its own; nothing else in that record depends on it.
- The scenario of the milestone, to come with the app, also opens the music beside a paused game and goes back to it, fills the memory until the app is closed, and starts a film over the music.

## What would change it

Measurements showing that a hidden app costs a game frames or memory that it misses, which would call for the separate service.

# 0109: The console keeps each session of each profile

Status: accepted (2026-12-31). Replaces [0108](0108-the-activity-of-a-profile.md). Built in part: the console writes its record, and a profile can turn it off or erase it. The pages that show it come later.

## Context
The pages that look back on a week, a month or a year ([issue 562](https://github.com/bathynomos/bathynomos/issues/562)) can only tell what was kept at the time. The totals by day of 0108 lose how long the longest evening was and at what hour somebody reads, and say nothing of who made a work or what kind it is. The project owner chose to keep each session: totals can always be made from sessions, never the reverse.

## Decision
One format serves games, books, films and music, in two parts.
- A **session** is the time that a profile spent on an item: the item's kind and a key that stays the same, when it started and ended in UTC, the seconds it lasted without the time spent paused, the seconds that the player's clock was ahead of UTC when it started, and details.
- An **item** is told by its kind and key, and is described once, with its title and details, so that the activity outlives the item's removal.

What is taken up again within 15 minutes of the end of its last session goes on with that session. A clock set back by more than that starts a new one.

Details are a JSON object, so that a new one needs no new format. An absent detail is unknown or zero, and what does not know a detail keeps the known value.

| Of | Name | What it is |
|---|---|---|
| item | `series` | the series or album that it belongs to |
| item | `makers` | a list: the artists, authors or directors |
| item | `genres` | a list |
| item | `year` | when the work came out |
| item | `season`, `episode` | the place of an episode in its series |
| item | `length` | how long a song or a film lasts, in seconds |
| item | `pages` | how many pages it has |
| item | `system` | the console that a game was made for |
| session | `achievements` | how many achievements were unlocked in it |
| session | `finished` | how many times the item was finished in it |
| session | `pages` | how many pages were read |
| session | `from`, `to` | the share of a book, from 0 to 1, where the session began and ended; one that goes on keeps its `from` |
| session | `plays`, `skipped` | how many times a song was started, and left for another before it counted as heard; written for music only |

- The console writes the kind `game`, whose key is the id of the game, with its `system`, its `achievements` and `finished`. The applications and BathynomOS Paper are to write their kinds in the same format, with the details that their files and servers give.
- The console writes a session with the total play time, in the same transaction, each time a game stops running. Apps have no play time.
- It stays on the console: nothing sends it to another device or a server. A record does not name its device; whatever puts several together does.
- It is on until a player turns it off, on the page of the profile, where it can also be erased. Neither touches the play time of the games.
- Both reach the applications of BathynomOS, which keep their record among their saves: they are started with `BATHYNOMOS_HISTORY=off`, so one that is already open follows at its next start, and erasing removes their files ([recipe protocol](../../protocols/recipe.md)). Earlier saves that were set aside keep what they had.
- It goes with its profile, and follows it when the home changes its id.
- A game is finished in the session whose unlocks first beat it, by the types that RetroAchievements gives the achievements of its core set: every one of its progression, and one of its winning conditions, each only if the set has some. What was unlocked on another machine does not count as a finish here, and a game without these types is never marked.

## Alternatives rejected
- **Totals by day and part of day** (0108): more discreet, but what it leaves out is lost for good.
- **A column for each detail:** every new one would change the stored format.
- **Local times only:** how long a session lasted across a change of the clock would be lost. UTC with the clock's lead keeps both.

## Consequences
- The record tells at what hours somebody plays, reads or listens to whoever can read the files of the console. It is why it stays there and can be turned off and erased.
- It takes more room than totals.
- Versions without it leave its tables alone. Such a version, rolled back to, may record a profile that turned its history off, keeps the activity of a profile that it removes, and leaves under the old id that of one whose id it changes.
- The activity starts with this change: what was played before has a total only.

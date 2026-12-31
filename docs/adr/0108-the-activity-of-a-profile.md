# 0108: The console keeps the activity of each profile, by the day

Status: accepted (2026-12-30). Built in part: the record is written, and a profile can turn it off or erase it. The pages that show it come later.

## Context
The library keeps one total of the play time and the date of the last session, for each profile and game. A page that looks back on a week, a month or a year ([issue 562](https://github.com/bathynomos/bathynomos/issues/562)) needs what was played when, and a total can never be taken apart again.

## Decision
- One format serves games, books, films and music. A row has the seconds that a profile spent on an item, for each day and each of its four parts of six hours, the first from midnight, and whether it finished it then. An item is told by its kind and a key that stays the same, and is described once, with its title and the series or album that it belongs to, so that the activity outlives the item's removal.
- The console writes the kind `game`, whose key is the id of the game. The applications and BathynomOS Paper are to write their kinds in the same format.
- Day and part are those of the player's clock at the time, so that a change of time zone moves nothing that is kept.
- The play time of a game is written with the total, in the same transaction, each time a game stops running. Time spent paused does not count. Apps have no play time.
- It stays on the console: nothing sends it to another device or a server.
- It is on until a player turns it off, on the page of the profile, where it can also be erased. Neither touches the play time of the games.
- It goes with its profile, and follows it when the home changes its id.
- No engine tells that a game was finished, so the console marks none.

## Alternatives rejected
- **One row for each session**, with its start and its end: more precise than a page needs, and more telling about who keeps which hours.
- **Days in UTC, turned into local ones when read**: a journey would move the past.

## Consequences
- The schema grows by two tables, which versions without it leave alone. Such a version, rolled back to, may record a profile that turned its history off, keeps the activity of a profile that it removes, and leaves under the old id that of one whose id it changes.
- The activity starts with this change: what was played before has a total only.

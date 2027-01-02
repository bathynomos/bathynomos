# 0121: The console saves power during the games that need little of it

Status: accepted (2027-01-02). Not tried on a real machine. Extends what [0048](0048-what-a-machine-can-run.md) measures in play, and adds a service to those of [0008](0008-no-in-house-privileged-code.md).

## Context
A handheld blows as loud for a game of 2010 as its processor makes it hot. The processor of a Steam Deck rises to its highest clock for a moment at each frame, whatever the game, and the last steps of the clock take the most power for the least speed. An emulated DS game has time to spare in every frame. Nothing in BathynomOS told the processor so: it ran as the kernel sets it, for every game alike.

Making less heat comes first in [#225](https://github.com/bathynomos/bathynomos/issues/225): it works on every machine, asks nothing of the fan, and saves the battery.

## Decision
**The engine says when little power is enough, and the console then saves it.** No machine, system or game is named, and the player sets nothing.

- **`bathynomos-emu` measures it in play.** After a stretch of 15 s without late frames, in which neither the busiest thread nor the GPU took more than half of the time, `Light` becomes true on `org.bathynomos.Game1`. The figures of half and below are estimates, to be corrected with those of real machines.
- **It is given up at the first sign of trouble**: five frames shown late within 3 s, whatever the cause. A file that is long to read counts as one. Little power is tried again after two minutes of play, then after twice as long each time, up to half an hour. What was late meanwhile is not held against the game, whose level and page do not change.
- **The console has its full power** while a game is paused, in the menus, and while the console does work of its own.
- **power-profiles-daemon applies it**, through the shell, which asks it to hold its `power-saver` profile. The daemon ends the hold with the connection that asked for it, so a shell that crashes leaves nothing behind. Its own policy allows it to the active session.
- **The daemon does not follow the battery.** It starts with the first light game, and would from then on slow the other games played unplugged.

On a processor with AMD's or Intel's P-State driver, the profile asks for efficiency over speed and turns the boost of the clock off. On a laptop or a handheld whose firmware has profiles, it also asks for the quiet one. Elsewhere, as on a processor that the older `acpi-cpufreq` drives, it changes nothing.

## Tried
On 2027-01-02, the daemon of Arch (0.30) ran on a simulated processor with AMD's driver. The hold turned the preference from `balance_performance` to `power` and the boost off, and the end of the connection put both back. The VM has no such processor: the scenario `services` checks only that the session may hold the profile.

Not known before a real machine: how much quieter it is, which driver a Steam Deck runs with this kernel, and how often a game is found light and then not.

## Cost
150 KB in the image for PCs, and about 5 MB of memory once a light game was played, until the console restarts. Nothing wakes up during a game: the engine measured already. The ARM images do not have the daemon, which would have nothing to set there.

## Alternatives
- **A limit in watts**, as SteamOS offers for each game (`power1_cap` of `amdgpu`). It is a ceiling: a game that draws less than it gains nothing, and one that needs more stutters. The right value differs by machine and by scene, and none was measured. It stays the next step of #225, once consoles have told what they draw.
- **A setting for the player**: a technical choice to make for each game, which most would never find.
- **A profile for each console**: a light game of a heavy console would stay loud, and the same list would be wrong on the next machine.
- **A lower voltage**: below the maker's own, a chip fails without warning.
- **Writing to `/sys` from a unit of ours**: code that runs as root, for what a service of the distribution does.

## What would change it
- Measurements that show light games still loud: the limit in watts, then the curve of the fan, both in #225.
- Games found light, then late, again and again: remember it with the game, as its level is.

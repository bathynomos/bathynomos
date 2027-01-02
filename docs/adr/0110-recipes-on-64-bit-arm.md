# 0110: Recipes on 64-bit ARM

Status: accepted (2027-01-01). Amends [0041](0041-recipes.md) (the format of recipes and of their indexes) and [0050](0050-an-image-for-64-bit-arm.md) (the ARM image had no recipes)

## Context
The ARM image left out the programs of recipes, because a recipe said nothing of the processor and its programs were built for x86-64. Some projects publish a build for 64-bit ARM too, and others can be built for it from their sources. The runner of recipes and its confinement are already compiled and tested on ARM.

## Decision
**A recipe names the processors its programs are for**, in `processors`, and a download may be for one of them alone, by its `processor` ([protocols/recipe.md](../../protocols/recipe.md)). An entry of an index names them too, so that a console knows what it can run without reading each recipe. The names are those of `[requires]` in the manifest of an engine.

- **`processors` has no default.** A recipe that forgot it would be offered where it cannot start.
- **Everything but the downloads is common**: the command, the variables, the preparation, the files of the player, the id and the saves. A game is one game on every console, and its saves go from one to the other. Where two builds differ, the downloads arrange it, by `root` and `into`.
- **The rules on downloads hold for each processor apart**: at least one, 32 at most, no path brought twice.
- **A build that the project does not publish** says who publishes it, as any part of a program does, by `from`, `licence` and `sources`.
- **The format stays 1**: no release has settled it. BathynomOS 0.2.1 and earlier refuse the new recipes, and a program installed from a recipe without `processors` is installed again.

**What a console cannot run is not offered.** A catalogue, and the list of BathynomOS's own apps, leave it out, so an update that drops a processor is not offered there either, and the installed version stays. The player put the file on a drive: that one is among the files that are not added, with "Can't run on this console".

**The ARM image has what the other has for recipes**: the engine `native`, the files of [recipe-offers.txt](../../protocols/recipe-offers.txt), with the Vulkan drivers of its machines, and what unpacks the downloads. Every night, in a VM, a native game is added from a drive to that image, and plays. Windows games stay out (0050).

## Alternatives rejected
- **A recipe for each processor**: two games in the library, each with its saves, and a player who must know which to take.
- **x86-64 when the recipe says nothing**: an old habit in a format that no release has settled.
- **Conditions in the rest of the recipe**: two recipes in one file. So far the layout of the files is all that differs.
- **Running the x86-64 programs through a translator**: slow on machines that are already small, and another thing between the game and the console.

## Consequences
- The author of a recipe has one more line to write, and a build for each processor to follow.
- An ARM build is often ours to make and to keep up to date, when its licence lets us publish it.

## What would change it
- Two builds whose command or variables cannot be made the same.

# Native test game and app

A program for Linux written for this repository, with two recipes: a game and
an app. `cargo xtask test-program` builds it, and writes the USB drives that
install them: `out/program/drive` for the game, with the recipe file, the
archive that the recipe downloads and `original.dat`, the file that the recipe
asks the player for, and `out/program/app-drive` for the app, without that file.

## The game

The preparation copies that file into the home directory; the game ends at once
without it. It then shows a white window and plays until it is stopped. The
`native-game` scenario reads what it writes, as a game writes its saves:

- `picture`, beside the program: one more byte each time it starts, once its
  first picture is with the compositor;
- `played`, in the home directory: one more byte every 100 ms;
- `presses`, there too: one more byte each time a button of any
  controller goes down, as `/dev/input` reports it;
- `typed`, there too: what is typed into its window, which is one text field,
  with Enter as a new line.

It plays a tone of 440 Hz as long as it runs, for the harness to hear. It ends
if PipeWire shows it anything but the outputs and what a stream needs, lets it
change them, record what they play, or be an output itself. It also ends if its network does not lead
to the server of the harness and the resolver, or leads to a loopback address of the console.

Of the image, it uses only what [recipes can count on](../../protocols/recipe-offers.txt).

## The app

Its recipe says `touch = true`, `network = true` and `drives = true`. For the
`touch-app` scenario it plays a video that a server of the harness gives, at a
tap of a finger the one of its USB drive, `drive.video`, and ends at the next
tap. A video here is one colour for each frame: the scenario proves that the
app reaches both sources and shows what it reads, not that a format is decoded.

## The game offered as an app

The same command writes in `out/program/bathynomos-app` what offers the program as one of
[BathynomOS's own apps](../../docs/adr/0052-bathynomos-own-apps.md), by the recipe `listed-app.toml`,
for the `bathynomos-app` scenario: a list for the image, and a release with a newer one, its recipe
and what that downloads. The key that signs both lists is made for the run and thrown away.

In `out/program/catalogue` are, for the `catalogue` scenario, the files of the server of a
[catalogue](../../docs/adr/0053-catalogues-for-every-player.md) that offers the program by the same
recipe, and the USB drive with the address of that catalogue. Its server gives the
download a part at a time: the scenario pauses and resumes it, restarts the console
while it goes, and only a download that goes on from where it stopped ends. The
catalogue also offers the engine below, by the recipe `engine-recipe.toml`: no page
shows it until the scenario turns on developer mode and installs it.

## As an engine that the player brings

The same command writes in `out/program/engine-drive` the USB drive of the
`player-engine` scenario: the program packed with [`engine.toml`](engine.toml) as
an engine for a system that BathynomOS does not know, a game of that system, and
`original.dat`, which the player imports for the engine.

The engine ends at once unless it is given that game, finds that file where it
asked for it, and is told the language of the console, English, in the word that its
manifest has for it. It then plays in the same way, but ends if a network is in reach,
and writes everything in the directory of the player's saves. It knows nothing of
BathynomOS: it says `starting` and, once SIGTERM asks it to stop, `exiting`.

Of the image, the program uses only what [recipes can count on](../../protocols/recipe-offers.txt).

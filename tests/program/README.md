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
  controller goes down, as `/dev/input` reports it.

It plays a tone of 440 Hz as long as it runs, for the harness to hear. Of the
image, it uses only what [recipes can count on](../../protocols/recipe-offers.txt).

## The app

Its recipe says `touch = true`. It shows the same window, and ends once a finger
has tapped it, for the `touch-app` scenario.

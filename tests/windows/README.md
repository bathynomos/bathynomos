# Windows test game

A Windows program written for this repository, built by
`cargo xtask test-windows-game` with MinGW-w64. The same command
makes its installer from `game.wxs`, with the `wixl` of msitools: an MSI package
that puts the program and a file in a folder of its own, and a shortcut in the
Start menu.

`patch.wxs` makes a patch, which adds a file to the folder of the game.

`asking.wxs` makes a second installer, which installs the same program under another
name, but only for someone who answers: it opens the window of `question.c`, which
wants a word typed, then a click on a button at the right of its middle, even when
the installation is silent.

It draws a white picture with Direct3D 11, through shaders of its own, and plays
until it is stopped. Without a Vulkan driver, it ends at once. The `games` and
`windows-game` scenarios read what it writes, as a game writes its saves:

- `picture`, beside the program: one more byte each time it starts, once its
  first picture has been drawn;
- `loopback`, in `%APPDATA%\BathynomOS Test`, once it has received its own message
  through the local address;
- `played`, there too: one more byte every 100 ms;
- `presses`, there too: one more byte each time a button of the first
  controller goes down, as XInput reports it.

It plays a tone of 440 Hz as long as it runs, for the harness to hear.

Named `crash.exe`, it fails with an access violation once its first picture has
been drawn.

`menus.c` is a second program, for 32 bits, as the games of the 1990s are. It makes a menu
as they did: a window of its own over a full-screen DirectDraw picture, drawn to that
picture. It checks that the two share what is drawn, that Windows says at each paint that
nothing erased the menu, and that what the menu covered is painted again. It writes
`right`, or what goes wrong, in the file `menus` beside it, and ends. Wine needs the
patches of `win32u` and `ddraw` in `image/proton/patches` for it.

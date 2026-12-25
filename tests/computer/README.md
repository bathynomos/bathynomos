# Test computer

The player's computer of the `computer` scenario, a second virtual machine beside
the console: Ubuntu with Sunshine, a test game and a screen that no graphics
processor draws. `cargo xtask test-computer` builds its disk and its kernel into
`out/computer` with mkosi. The packages come from a dated snapshot of Ubuntu's
archive, and Sunshine from the image of its publisher that the tests of
`hearth-gamestream` use too. The command needs `mkosi`, `apt`, `dpkg`,
`ubuntu-keyring` and `skopeo`, and runs as root or where mkosi can create
namespaces.

It has two cables. The first leads to the console: the computer gives the console
an address there, as the router of a home does, and nothing else is on that
network. The second leads to the harness, which types the digits of a pairing in
Sunshine's own page through it, as `player` with the password `password`. Nothing
leads to the Internet.

Sunshine offers its desktop and "Test Game", with a cover. The game, `game.c`,
plays while a controller is connected, and is black and silent otherwise. It
shows:

- a band over the top tenth of the picture, whose colour changes every second;
- below, from 80 to 90 % of the height, a square a tenth as wide as the picture
  for each button held: from the left A (green), B (red), X (blue), Y (yellow),
  L and R (grey), up and down (magenta), left and right (cyan).

It plays a tone of 440 Hz, and writes a line for each thing it notices to a
serial port that the harness keeps as a file:

- `started` and `closed`, as it starts and as it is asked to stop;
- `controller connected` and `controller gone`;
- `press`, each time a button goes down;
- `second`, for each second played.

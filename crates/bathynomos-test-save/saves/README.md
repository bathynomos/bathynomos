# Kept saves

One save for each system, as its engine left the save directory: the container, the files of
the core, or the player's layer. The tests whose name has `kept` put one on a new console and
check that the game finds what it saved
([ADR 0046](../../../docs/adr/0046-saves-and-profiles-across-consoles.md)).

A test of the library also sends each of them from one console to another, which must get it
whole.

The saves of consoles are written by BathynomOS's own test games. Those of `pc` and `native` are
written by scripts over the real engines and their layers, with a stand-in for Proton: they
show that a later version stacks the player's layer as before, not that Proton reads an old
prefix.

None of these games has a clock or several discs. Two other tests spell out the bytes of such
saves: that of `bathynomos-container` for the first version of the container, and those of
SameBoy for the clocks of its cartridges.

They are written anew until the first version that anyone installs, an alpha included, which
freezes them. From then on a set is never written again: a test that fails on one means that
players would lose their progress.

## What a new version of a core may change

The tests compare what a game finds, not bytes. A new core or engine may lay out a new save
differently or write other files beside it, as long as it still reads the kept one. One that
cannot converts the old save, or keeps a reader for it. A later release that changes a format
keeps a set in that format beside the first, under another name.

## Writing them

Only for a new system, or on purpose before they are frozen. Delete the archives to write,
then run their tests with `BATHYNOMOS_WRITE_SAVES=1`, which writes a save on a new console before
reading it:

```sh
BATHYNOMOS_WRITE_SAVES=1 BATHYNOMOS_CORES_DIR=<built cores> \
  cargo test -p bathynomos-emu --test cores --test cores-ps1 --locked -- kept
BATHYNOMOS_WRITE_SAVES=1 cargo test -p bathynomos-native -p bathynomos-pc --test level2 --locked -- kept_save
```

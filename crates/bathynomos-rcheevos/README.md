# bathynomos-rcheevos

Safe bindings to [`rcheevos`](https://github.com/RetroAchievements/rcheevos), which evaluates achievements ([ADR 0090](../../docs/adr/0090-achievements.md)).

`rcheevos/` is release 12.5.0, commit `1433173220a7eaede6a9ed7a18e94117be1821e0`, unchanged. It holds what evaluates conditions and finds the memory of a console. Left out: the rest of the library (`rc_client`, `rapi`, the digests of games), its tests and the files of other build systems. `include/libretro.h` is the copy in its `test/`, which `rc_libretro.c` needs.

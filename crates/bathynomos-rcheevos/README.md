# bathynomos-rcheevos

Safe bindings to [`rcheevos`](https://github.com/RetroAchievements/rcheevos), which evaluates achievements, tells the games that the service RetroAchievements knows and says how to talk to it ([ADR 0090](../../docs/adr/0090-achievements.md)).

`rcheevos/` is release 12.5.0, commit `1433173220a7eaede6a9ed7a18e94117be1821e0`, unchanged. Left out: its complete client (`rc_client`), the requests of its editor, the digests of Nintendo 3DS and MS-DOS games, its tests and the files of other build systems. `include/libretro.h` is the copy in its `test/`, which `rc_libretro.c` needs.

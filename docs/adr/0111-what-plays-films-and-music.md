# 0111: What plays films and music is a program apart from the pages

Status: accepted. Amends [0062](0062-music-behind-a-game.md), which rejected a service apart from the app, and [0052](0052-bathynomos-own-apps.md), whose apps for films, books and music become one part of the system.

## Context
Multimedia is no longer three apps: its pages are part of the interface, shown by the shell on a console and by an application on a phone or a computer. They cannot decode what they show. A film or a song comes from strangers, and a fault in a decoder would reach the process that draws home and holds the controllers. 0062 rejected a player in the shell for that reason.

It also rejected a service apart from the app, because that made two programs for one thing. The app was the sandbox then. Now that the pages are in the interface, the separation has to be somewhere else.

## Decision
- **`bathynomos-player-mpv` plays, and nothing else.** It is libmpv behind a socket, started by whoever shows the pages, and ends with it. `bathynomos-player` has the other side: the queue, what a press does to it, and the messages.
- **It is given open files, never paths.** Each order that names a song comes with the descriptor of its file. Before libmpv starts, the program gives up with Landlock every file but those of the system, all writing outside `/dev` and other programs; with seccomp, every socket but those of this machine. What reads a server stays in the application, which has its keys.
- **What is not on a drive comes with a socket in place of its file.** The program asks for the bytes that it wants, and the application fetches them: for libmpv it is a file like any other, and the program needs no network.
- **It only runs while something is to be heard.** It starts with the first song and ends with the last, so that multimedia costs nothing to a game once it is silent.
- **`bathynomos-film-reader-ffmpeg` reads films without playing them**: how long they are, their covers and their pictures at any moment, for the pages and for the seek bar. It is FFmpeg in a process of its own for each film, which needs neither sound nor devices, so `bathynomos-confined` leaves it nothing but the film and a socket. A film that ends it has no picture, and the pages go on.
- **The chip draws a film, and its pictures stay there.** The pages tell which chip draws them, by its render node. The program draws with OpenGL ES on four buffers of GBM and shares them as `dma-buf`s, which the pages draw as textures. It tells of a picture once the chip has ended it, since not every driver makes who reads wait, and the pages keep the one before until the next is drawn. libmpv has the same render node for what decodes with VA-API.
- **Without that, the processor draws it** in memory that both processes see, at 1920x1080 at most: where the pages are not drawn with EGL, where the driver shares nothing, and once it has refused a picture, for which the film is opened again at its place.
- **Its end is not the end of the music.** Another one starts at the place that was reached. A file that ends the player twice at the same place is left for the next one, and after five failures in a row the music stops.
- **The bounds of 0062 hold for it**: on a console it has a unit of its own, with its memory bounded, and the kernel takes it before the game.

## Risks
- **An old kernel has no Landlock**, as those that some boards get from their maker, and one before 6.12 lets the program end others of the same user. It plays all the same and says so in the journal. On a console its unit bounds it too.
- **The services that listen at a path are in reach**, since the program needs that of the sound: a fault in a decoder could listen to a microphone where the service lets it, or ask the session bus to start something. Only a unit that hides their paths closes that, which a console gives it.
- **Unverified**: a real chip. The way through one was tried in a virtual machine whose chip, `vgem`, is drawn by the processor; the test that does is `a_chip_draws_a_film_as_well`. Decoding with VA-API was not tried at all.
- **Two chips**: where one draws and another decodes, as on a Switch, the render node of the first does not open the second. Films are decoded by the processor there until that is settled.

## Alternatives rejected
- **libmpv in the shell**: the reason of 0062 stands.
- **The seccomp filter of `bathynomos-confined`** for what plays too: sound needs threads, devices and a service.
- **Paths instead of descriptors**: the program would need the drives of the player, whose places are not known when it starts.
- **A program for each song**: there would be a gap between two.
- **A surface of the film under that of the pages**, which the compositor would put together: the pages would have to be transparent, and nothing of them could be behind the film.

# 0110: What plays films and music is a program apart from the pages

Status: accepted, built for sound. Amends [0062](0062-music-behind-a-game.md), which rejected a service apart from the app, and [0052](0052-bathynomos-own-apps.md), whose apps for films, books and music become one part of the system.

## Context
Multimedia is no longer three apps: its pages are part of the interface, shown by the shell on a console and by an application on a phone or a computer. They cannot decode what they show. A film or a song comes from strangers, and a fault in a decoder would reach the process that draws home and holds the controllers. 0062 rejected a player in the shell for that reason.

It also rejected a service apart from the app, because that made two programs for one thing. The app was the sandbox then. Now that the pages are in the interface, the separation has to be somewhere else.

## Decision
- **`bathynomos-player-mpv` plays, and nothing else.** It is libmpv behind a socket, started by whoever shows the pages, and ends with it. `bathynomos-player` has the other side: the queue, what a press does to it, and the messages.
- **It is given open files, never paths.** Each order that names a song comes with the descriptor of its file. Before libmpv starts, the program gives up with Landlock every file but those of the system, all writing outside `/dev`, other programs and TCP. What reads a server stays in the application, which has its keys.
- **It only runs while something is to be heard.** It starts with the first song and ends with the last, so that multimedia costs nothing to a game once it is silent.
- **`bathynomos-film-reader-ffmpeg` reads films without playing them**: how long they are, their covers and their pictures at any moment, for the pages and for the seek bar. It is FFmpeg in a process of its own for each film, which needs neither sound nor devices, so `bathynomos-confined` leaves it nothing but the film and a socket. A film that ends it has no picture, and the pages go on.
- **Its end is not the end of the music.** Another one starts at the place that was reached. A file that ends the player twice at the same place is left for the next one, and after five failures in a row the music stops.
- **The bounds of 0062 hold for it**: on a console it has a unit of its own, with its memory bounded, and the kernel takes it before the game.

## Risks
- **An old kernel has no Landlock**, as those that some boards get from their maker. The program plays all the same and says so in the journal. On a console its unit bounds it too.
- **The sound service is in reach**, which the program needs: a fault in a decoder could listen to a microphone where the service lets it.
- **Unverified**: how the pictures of a film pass to the pages without a copy. It is settled with the films.

## Alternatives rejected
- **libmpv in the shell**: the reason of 0062 stands.
- **The seccomp filter of `bathynomos-confined`** for what plays too: sound needs threads, devices and a service.
- **Paths instead of descriptors**: the program would need the drives of the player, whose places are not known when it starts.
- **A program for each song**: there would be a gap between two.

# The home service

`bathynomos-home` is an optional program for a machine of the home that is always on, such as a small board, a NAS or an old computer. It keeps the saves of every console, with more earlier ones than a console does, and games. It gives the books of a directory to applications too, though none asks it for them yet. Two consoles that are never on together share their saves through it. BathynomOS never needs it, and consoles go on without it. It has no account, no web page, and makes no connection to the Internet. [ADR 0085](adr/0085-the-home-service.md) describes how it works.

> No version is published yet: the program is built from this repository.

It needs Linux on a 64-bit PC or a 64-bit ARM processor. Nothing else has to be installed for the program itself.

## Build it

With the Rust toolchain, and `musl-gcc` from the package `musl-tools` of Debian and Ubuntu, in this repository:

```sh
target=x86_64-unknown-linux-musl   # on ARM: aarch64-unknown-linux-musl
rustup target add $target
TARGET_CC=musl-gcc cargo build --release --locked --package bathynomos-home --target $target
```

The program is `target/$target/release/bathynomos-home`.

## Install it in a container

Make the image. `podman` takes the same commands as `docker`.

```sh
install -D --target-directory=out/home/usr/bin target/$target/release/bathynomos-home
mkdir --parents out/home/data
docker build --tag bathynomos-home --file crates/bathynomos-home/dist/Containerfile out/home
```

Before you give the image to anyone else, `cargo xtask licenses home --destdir out/home` adds the licences of what the program is made of, and the image is made again.

Then start it, with your directories of games and of books in place of those of `/srv`, or without these lines:

```sh
docker run --detach --name bathynomos-home --restart unless-stopped \
    --network host --read-only --cap-drop ALL --security-opt no-new-privileges \
    --cpu-shares 128 \
    --volume bathynomos-home:/data \
    --volume /srv/games:/games:ro \
    --volume /srv/books:/books:ro \
    bathynomos-home
docker exec bathynomos-home bathynomos-home status
```

- **`--network host` is needed**: consoles find the service by announcements, which do not enter the network of a container, and the service would take every address for that of the container's router.
- **It does not run as root**, but as the user 65532, to whom a new volume belongs. That user must be able to read the directories of games and of books.
- **To keep the data in a directory of yours**, make it first, then run the container as its owner: `--user "$(id -u):$(id -g)" --volume "$HOME/bathynomos-home:/data"`. Podman without root also needs `--userns keep-id`.

## Install it with systemd

```sh
sudo install --target-directory=/usr/local/bin target/$target/release/bathynomos-home
sudo install --mode=0644 --target-directory=/etc/systemd/system crates/bathynomos-home/dist/bathynomos-home.service
sudo systemctl daemon-reload
sudo systemctl enable --now bathynomos-home
sudo bathynomos-home status
```

It runs under an account that only exists meanwhile, sees no home directory, writes only in `/var/lib/bathynomos-home`, and leaves the processor and the disk to the rest of the machine first. Its log is in `journalctl --unit bathynomos-home`.

To change its options, run `sudo systemctl edit bathynomos-home`, write for example what follows, then `sudo systemctl restart bathynomos-home`:

```ini
[Service]
Environment=BATHYNOMOS_HOME_GAMES=/games
BindReadOnlyPaths=/srv/games:/games
Environment="BATHYNOMOS_HOME_NAME=Living room"
```

`BindReadOnlyPaths=` shows the service one directory, even one in a home, which it cannot see otherwise. Its account belongs to nobody, so every account must be able to read the files there.

## Pair it with a console or an application

On the machine, in a terminal:

```sh
docker exec --interactive --tty bathynomos-home bathynomos-home pair   # in a container
sudo bathynomos-home pair                                              # with systemd
```

On the console, open Settings, Network, My devices, Add a console, and choose the service. For an application, on a phone or an e-reader, use `pair --application`, and add the service from the application. Both then show six digits. If they are the same, say so on both. The command waits for ten minutes.

An application can be paired whether the service has a home or not. It reads the books of the service, and sees neither saves, nor games, nor the other devices. The consoles do not show one that was paired here.

One console is enough: the others of its home get to know the service through it, and the service gets to know them. Each still has to be connected to it once.

Its pages are kept for a player of the home, and are the same on every device that this player reads on. With a single player, or as long as no console told the service of any, there is nothing to choose. With several, `reader` says who reads on each application.

Four more commands speak to the service, in the same way:

| Command | What it does |
|---|---|
| `books` | Lists the books of the directory of books, by series |
| `devices` | Lists the devices of the home, and says which are connected |
| `reader <device> <player>` | Chooses the player who reads on an application |
| `remove <device>` | Takes a device out of the home, by its name or by the start of its key as `devices` shows it. That device can only come back by being paired again |

A removal is for ever and holds for the whole home: use `remove` for a device that is lost or sold. To put the service itself in another home, take it out on one of its consoles, in My devices. A service that is taken out keeps its saves and its games. It can be paired again, with the same home or with another one: the consoles of that home get access to all that it keeps.

### When a console does not find it

- The console and the machine have to be in the same network. A guest network often keeps its devices apart.
- A firewall on the machine has to let in UDP port 43270, and UDP port 5353 for the announcements. `bathynomos-home status` shows the port, which is another one if 43270 was taken.
- On the console, "Type an address" in "Add a console" takes the address of the machine, with a colon and the port if it is another one.

## Options

`bathynomos-home serve` takes each as an argument or as an environment variable. The other commands take the first one.

| Argument | Variable | What it sets |
|---|---|---|
| `--data` | `BATHYNOMOS_HOME_DATA` | The directory where it keeps everything: `/var/lib/bathynomos-home`, and `/data` in the container |
| `--games` | `BATHYNOMOS_HOME_GAMES` | A directory of games: none, and `/games` in the container |
| `--books` | `BATHYNOMOS_HOME_BOOKS` | A directory of books: none, and `/books` in the container |
| `--name` | `BATHYNOMOS_HOME_NAME` | The name that consoles show: that of the machine |
| `--allow` | `BATHYNOMOS_HOME_ALLOW` | More addresses to answer, such as `10.8.0.0/24`: none. Several are separated by commas |
| `--history-limit` | `BATHYNOMOS_HOME_HISTORY_LIMIT` | What the earlier saves of all games may take, in K, M, G or T: `20G` |

An empty variable counts as one that is not set.

`RUST_LOG=debug` makes the log longer.

## Which addresses it answers

- the private and link-local ones: `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, `169.254.0.0/16`, `fc00::/7`, `fe80::/10`, and those of the machine itself;
- the IPv6 networks that the machine is in, which it looks up again as the router changes them;
- those of `--allow`. A private tunnel may need it: Tailscale, for example, gives addresses in `100.64.0.0/10`.

`bathynomos-home status` shows the last ones. These addresses are only a first barrier: the service answers no device that is not of its home, but for a console that is being paired.

**It is made for a machine at home, not for a rented server.** There, the private ranges and the IPv6 network of the machine can hold machines of other customers, and the service cannot tell them from yours. If you run it there all the same, close the machine's firewall to everything but your tunnel.

## The games directory

The service only reads the directory of `--games`: it never changes, renames or deletes anything there. It must be apart from the directory of data, neither inside the other. Games that consoles send are kept in the directory of data.

Consoles see its games among those of the home, and import the one that a player chooses as they do from a USB drive. A game is offered once its files have stayed the same for a minute and a half. The installers of Windows games, updates and add-ons are left out.

Compressed discs (`.chd`) are read by a process that first gives up every right but reading its file, with the seccomp filters of Linux. Docker and the unit above allow it. Where it is refused, these discs are not offered, and the log says that the reader of discs cannot be confined.

## The books directory

The service only reads the directory of `--books` too. It takes novels (`.epub`), comics and manga (`.cbz`, `.cbr`, or the same as `.zip` and `.rar`) and `.pdf`, in directories arranged as you like, up to 16 deep. It leaves out what starts with `.` and the directories that other systems put there, whose names start with `@`, `#` or `$`, and it follows no link.

`bathynomos-home books` lists them by series. The books of a directory are a series, which has the name of the directory; its files tell their numbers, as in `Blake T2.cbz` or `Blake - Tome 12 - The Tower.cbz`. A novel that names its series goes in that one, wherever it is. One that names none, and whose file has no number, is alone. A comic that is in no directory of its own goes in the series that it names. Directories called `Manga`, `Comics` or `Novels` at the top hold series, or authors with their series. What a file tells of its authors counts more than the names of directories.

What another program wrote beside a book counts before what the book tells: `Boats.opf` or `Boats.xml` beside `Boats.epub`, in the formats OPF and ComicInfo, or `metadata.opf` in a directory that has one book, as Calibre arranges them. A comic goes in the series that such a file names, whatever its directory. The service never changes these files.

A book appears once its file has stayed the same for a minute and a half, and the first look at a large directory takes several rounds. A book stays the same one when its file is moved, renamed, or completed by another program.

Applications get a small cover of each book: the picture that a novel names as such, or the first page of a comic. A PDF has none. The service makes a cover when it is first asked for, and keeps it in its own directory.

Books are read by the same kind of process as compressed discs. Where it cannot give up its rights, no book is read, and `status` says so.

## Backups

Stop the service first: a copy made while it runs may miss what is being written. Then copy the whole directory of data, and start the service again.

```sh
docker stop bathynomos-home
docker cp --archive bathynomos-home:/data bathynomos-home-backup
docker start bathynomos-home
```

```sh
sudo systemctl stop bathynomos-home
sudo cp --archive /var/lib/bathynomos-home/. bathynomos-home-backup
sudo systemctl start bathynomos-home
```

To bring a copy back, stop the service, put the content of the copy in place of that of the directory of data, and start the service. Consoles then give it again the current saves that the copy lacks. Under systemd, `sudo cp --archive bathynomos-home-backup/. /var/lib/bathynomos-home` is enough: the files get their account at the start.

## Who can read the saves

The saves are stored as they are, not encrypted. Whoever administers the machine, or gets hold of its disk or of a backup, can read them. The other accounts of the machine cannot: the service makes its directory for its own account alone. One that you made yourself keeps the permissions you gave it.

## Remove it

This deletes the saves and the games that the service keeps. The directories of `--games` and `--books` stay.

```sh
docker rm --force bathynomos-home
docker volume rm bathynomos-home
docker image rm bathynomos-home
```

```sh
sudo systemctl disable --now bathynomos-home
sudo systemctl clean --what=state bathynomos-home
sudo rm --recursive --force /etc/systemd/system/bathynomos-home.service /etc/systemd/system/bathynomos-home.service.d
sudo rm /usr/local/bin/bathynomos-home
sudo systemctl daemon-reload
```

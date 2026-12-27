# 0083: The network of a program is its own, joined to the console's by pasta

Status: accepted (2026-12-24), amended (2026-12-25) for the engines of the player. Amends [0020](0020-offline-first-and-player-engines.md) (how an engine has a network) and [0041](0041-recipes.md) (what `network` waited for)

## Context
A recipe can say that its program has a network ([0041](0041-recipes.md)). For that, [0020](0020-offline-first-and-player-engines.md) lifted `PrivateNetwork=` from the unit, and kept the console's own services out of its reach with `IPAddressDeny=`. It left to prove that a user manager can apply this filter.

It cannot: systemd attaches the filter as a BPF program, which only the system manager may do, and a user manager starts the unit without it. BathynomOS's session is a user manager. In the console's network without a filter, a program would reach every service on a loopback address or an abstract Unix socket, today and in any later version.

## Decision
**A program with `network` keeps a network of its own**, as any game has. `PrivateNetwork=` stays. [pasta](https://passt.top/), which containers without privileges use, joins it to the console's: it makes an interface in the program's network, and opens an ordinary socket of the console for each connection that the program makes.

**What the program reaches**: the internet and the home network, where the player's media server is. The console is on that network too. A program has the console's own address, so what it asks at that address stays in its own network; but it can reach what the console offers there at another one, as when it started before the console had a network. So a service of the console on the home network must stand a program as it does any device of the home. 0020 accepted this, and [0047](0047-a-phone-as-second-screen.md), the only service that will listen there, asks every device for its key.

**What it does not reach:**
- the loopback addresses of the console, and its abstract Unix sockets;
- the devices that announce themselves by multicast, which pasta does not carry.

Nobody reaches what the program listens on, neither the console nor the home network.

**Names** are resolved by the console: pasta sends what the program asks at 169.254.1.1 to systemd-resolved, and `resolv.conf` names that address in the program's sandbox.

**A small service starts pasta**, `bathynomos-app-network`, one for each connection to its socket. pasta must run outside the sandbox, and enter the network of the engine once this exists.
- The engine connects before it starts the program, and waits for the answer, 5 s at most. The program starts once its network is ready, or without one if that fails.
- The service learns which process asks from the kernel, not from what the engine says.
- The network lasts as long as the connection, which ends with the engine. If pasta fails before, the service says so in the journal, and the program has no network until it is opened again.
- The socket is in the sandbox only if the recipe has `network`, and the engine covers it before the program starts: a program would otherwise have pasta join networks that it makes.

A program that starts on a console without a network has its interface already, and its connections work once the console has a network.

### Engines of the player
An engine that the player brings has the same network when its manifest has `network = true` ([0073](0073-what-a-player-engine-may-declare.md)). It may know nothing of BathynomOS, and it is itself what must not reach the socket, whether or not it answers the shell. So a program of BathynomOS, **`bathynomos-engine-init`, is the first process of its unit** and does what `bathynomos-native` does for a recipe:
- It asks for the network, and starts the engine once it is there, or without one if that fails.
- It covers the socket in a mount namespace of its own user namespace. The engine starts there without privileges, and can uncover the socket neither there nor in a namespace that it makes.
- It keeps the connection until the engine ends. The engine does not inherit it.
- It takes the place of `catatonit`: it passes SIGTERM on, collects the processes that end, and ends with the status of the engine, or 128 and the number of the signal that ended it.

An engine that serves `org.bathynomos.Game1` is then no longer the main process of its unit, which takes notifications from all its processes (`NotifyAccess=all`). An engine without a network keeps the unit it had. What `bathynomos-native` and it share, the connection and the cover, is in the `bathynomos-program` crate.

## Alternatives rejected
- **The console's network without a filter**: a service that means to listen for the console alone, on a loopback address or an abstract socket, would be open to every app.
- **A filter applied by the system manager** on the whole session: it would also stop the local address of a game's own network, through which Windows programs talk to each other, and it does not hide abstract sockets.
- **`catatonit` started by the program that joins the network**, for the engines of the player. In its place, by `exec`, it would hand the connection on to the engine, or need one more process to keep it. As its child, it would have a parent that must pass signals on, collect processes and report a status, which is all that it does.
- **The init of BathynomOS for every engine of the player**: an engine without a network has nothing of BathynomOS in its unit, and gains nothing from it.
- **Rules of nftables for the units of apps**: they need a privileged service that follows each unit, against [0008](0008-no-in-house-privileged-code.md).

## Consequences
- The image gains the package `passt`, for x86-64 as the recipes. The image for ARM does not have it yet: an engine of the player starts there without a network, and the journal says why.
- Tried with the version of the image, outside it: a page on the internet, a question to the resolver, and no answer from the loopback addresses of the console. The network was ready in less than 20 ms.
- The scenario `native-game` checks in a virtual machine that a program in its sandbox reaches the network, resolves a name and reaches no loopback address, and that only the resolver listens on the console. A console that gets its network after the program has started was tried outside the image.
- The checks of `bathynomos-games` start engines of the player with a network under systemd: in CI with a stand-in for the service, and in the scenario `games` with the one of the image. What such an engine reaches is what the program of `native-game` reaches: no scenario repeats it. Unverified until they run.
- On a network without a router, the program reaches the machines of that network by their addresses, but resolves no name: 169.254.1.1 is behind its default route, and it has none.
- When the console changes network, the program's interface keeps the address of the first. New connections go through the new network.

## What would change it
- An app that must find devices on the home network, such as a media server that only announces itself.
- A program that others must reach, such as a game that hosts a match.
- systemd giving user managers its filter: pasta would still hide more.

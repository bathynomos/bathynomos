# 0098: The memory goes to the game first: compressed swap

Status: accepted (2026-12-25).

## Context
- Hearth runs on machines with 1 GB of memory. In a VM of that size, a game for the Game Boy Advance left about 455 MB, and the shell behind it held 208 MB that it does not touch until the player comes back.
- The kernel can drop the files that programs map and read them again, but without swap it cannot take back what they wrote in memory. A large game then ends for lack of memory while the shell sits on more than a hundred megabytes.
- Swap on the disk wears out memory cards, is slow, and would write the memory of games to a storage that the player can take away.

## Decision
- **Compressed swap in memory (zram), on every machine**, set up by systemd's `zram-generator`: half the memory and 4 GiB at most, its default, compressed with zstd. It takes no memory until the kernel has to make room, so machines with plenty do not pay for it.
- **The kernel prefers it to dropping files** (`vm.swappiness=180`): a page comes back from it some ten times faster than from a memory card, and dropped files are the programs in use. Neighbouring pages are not read along (`vm.page-cluster=0`).
- **zswap is off.** Arch's kernel for x86-64 turns it on, and it would compress the same pages a first time.
- **The kernel chooses what goes**: the pages that nobody used for the longest time, which are those of the shell during a game. No unit has a limit or a guaranteed share for this.
- **A budget for the whole system, on the smallest machines**: with 1 GB, a small game on a screen of 1280x800 and everything else that runs may take 620 MiB. The play scenario reads it from the kernel at the end of ten minutes and fails over it. The larger the machine, the more is left; what the system takes does not grow with its memory. The limits for each program ([0005](0005-four-level-cloud-validation.md)) stay.

## Alternatives rejected
- **Stopping the shell during a game**: it supervises the game, opens quick access and answers controllers. Coming back to home would last as long as starting it.
- **A guaranteed share for the game** (`MemoryLow=`): each parent of the unit must have one too, and the right size depends on the game. It answers a problem that the age of pages has already solved here.
- **Having the shell compressed at each launch** (`memory.reclaim`): work for nothing on the machines that have room.
- **lz4**: faster, but keeps less. Coming back to home reads about a hundred megabytes at most.

## Consequences
- Measured in the VM of 1 GB, by asking the kernel to take back all it could from the shell during a game: 124 MB of its memory took 22 MB compressed, and it kept 6 MB as they were. Under this load the shell costs 28 MB instead of 208.
- Measured in the same VM with a second program that takes 520 MB of data that does not compress, where 371 MiB were left: nothing was stopped, the shell went from 249 to 49 MB and the compositor from 107 to 36, and 202 MB took 26 MB compressed. Home came back 2.3 seconds after the game ended, with an emulated processor.
- Unverified on a real machine: how long home takes to come back from there, and whether a game feels it.
- The ARM image needs the package in its container (0050) and a kernel with zram and zstd, which Arch Linux ARM's has.

## What would change it
- A machine so slow that decompressing is felt when home comes back.
- A game that swaps all the time: its pages would then have to stay, with a guaranteed share.

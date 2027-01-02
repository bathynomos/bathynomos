# 0098: The memory goes to the game first: compressed swap

Status: accepted (2026-12-25).

## Context
- BathynomOS runs on machines with 1 GB of memory. In a VM of that size, a game for the Game Boy Advance left about 455 MB, and the shell behind it held 208 MB that it does not touch until the player comes back.
- The kernel can drop the files that programs map and read them again, but without swap it cannot take back what they wrote in memory. A large game then ends for lack of memory while the shell sits on more than a hundred megabytes.
- Swap on the disk wears out memory cards, is slow, and would write the memory of games to a storage that the player can take away.

## Decision
- **Compressed swap in memory (zram), on every machine**, set up by systemd's `zram-generator`: half the memory and 4 GiB at most, its default, compressed with zstd. It takes no memory until the kernel has to make room, so machines with plenty do not pay for it.
- **The kernel prefers it to dropping files** (`vm.swappiness=180`): a page comes back from it some ten times faster than from a memory card, and dropped files are the programs in use. Neighbouring pages are not read along (`vm.page-cluster=0`).
- **Huge pages where at least seven pages in eight are in use** (`khugepaged/max_ptes_none=64`). In the background, the kernel gathers the memory of programs into pages of 2 MiB, which makes large programs faster. By default one page of 4 KiB in use is enough, and it fills the rest with zeros, which takes again what a program had released. Up to an eighth is worth the speed. A program still gets huge pages when it asks for that much at once; when memory runs short, the kernel splits those with more than an eighth of zeros and takes these back, which it does not do by default. The kernel of Arch Linux ARM has no huge pages.
- **zswap is off.** Arch's kernel for x86-64 turns it on, and it would compress the same pages a first time.
- **The kernel chooses what goes**: the pages that nobody used for the longest time, which are those of the shell during a game. No unit has a limit or a guaranteed share for this.
- **A budget for the whole system, on the smallest machines**: with 1 GB, a small game on a screen of 1280x800 and everything else that runs may take 510 MiB. The play scenario reads it from the kernel at the end of ten minutes and fails over it, counting what it could not give back at once, and logs what each process holds; it therefore runs with 1 GB, as the import scenario does. The larger the machine, the more is left; what the system takes does not grow with its memory.
- **A target for each part, set from what a game needs and not from what the part takes today**, in the [table below](#targets). The limits of the scenarios ([0005](0005-four-level-cloud-validation.md)) say what a build may not exceed; a change that saves something lowers the limit it concerns, until the target is reached.
- **What is added says what it costs there.** The PR gives its memory, its wake-ups during a game and its size in the image, and its review checks them.

## Targets
The machine has 1 GB, of which the kernel leaves some 880 MiB to programs. The figures are what each part holds of its own during a small game, before anything is compressed, in MiB. Those of today are the ones of the second measurement [below](#consequences), before its pressure, in a VM without a GPU: the shell and the compositor draw with the processor there, and a graphics context costs the shell about 10 MB instead of 2 with the driver of an Adreno 618.

| Part | Today, in a VM | Under pressure, compressed | Target |
|---|---|---|---|
| Compositor | 107 | 36 | 64 |
| Shell, behind the game | 249 | 49 | 128 |
| Game host, with the game | 70 | | 48, and what the game itself needs |
| Kernel, system services and sound | about 134 | | 110 |
| All | 560 | | 350, which leaves 530 to a game |

The other costs during a game nobody touches: at most 10 wake-ups a second for the shell and for InputPlumber, checked by the play scenario, and a system of at most 1,975 MB on the disk, raised by 75 for NVIDIA's firmware and NVK ([0080](0080-the-open-driver-for-nvidia-cards.md)), checked as the image is built. Processor time is not a limit in the cloud, where it is that of the drawing.

A real machine answers in one step: a game played from the [self-test drive](0061-a-drive-that-tests-a-machine.md) for a few minutes leaves the memory and the processor time of each part in `report.toml`, under `cost`.

## Alternatives rejected
- **Stopping the shell during a game**: it supervises the game, opens quick access and answers controllers. Coming back to home would last as long as starting it.
- **A guaranteed share for the game** (`MemoryLow=`): each parent of the unit must have one too, and the right size depends on the game. It answers a problem that the age of pages has already solved here.
- **Having the shell compressed at each launch** (`memory.reclaim`): work for nothing on the machines that have room.
- **No huge pages for the shell and the compositor only** (`MemoryTHP=disable`): the kernel then comes to the memory of the game sooner. In the scenarios, the compositor took some 65 MiB less and the game up to 140 more.
- **Huge pages only from memory wholly in use** (`max_ptes_none=0`), **or only for programs that ask for them** (`transparent_hugepage=madvise`): a large program loses the speed as soon as it has released a page here and there, or if it does not ask ([below](#consequences)).
- **lz4**: faster, but keeps less. Coming back to home reads about a hundred megabytes at most.

## Consequences
- Measured in the VM of 1 GB, by asking the kernel to take back all it could from the shell during a game: 124 MB of its memory took 22 MB compressed, and it kept 6 MB as they were. Under this load the shell costs 28 MB instead of 208.
- Measured in the same VM with a second program that takes 520 MB of data that does not compress, where 371 MiB were left: nothing was stopped, the shell went from 249 to 49 MB and the compositor from 107 to 36, and 202 MB took 26 MB compressed. Home came back 2.3 seconds after the game ended, with an emulated processor.
- The first image built with this decision, and without what only builds and developers read, takes 1,879 MB instead of about 2,350. In its play scenario, the system and the game took 515 MiB and left 369.
- Measured with sixteen runs of the play scenario on one image, on processors of both makers: with the kernel's default, the whole took from 536 to 581 MiB, depending on how far the kernel had come in ten minutes; from 515 to 519 with only memory wholly in use gathered, and from 516 to 521 without huge pages. With the setting chosen, five runs on the image that has it took from 520 to 524. These totals leave out the free pages that each processor keeps in a list of its own, from 3 to 22 MiB, which the kernel does not count as available though it takes them back when memory runs short.
- The speed at stake, measured on Linux 6.18 with a program that reads 512 MiB of its memory at random and does nothing else, the worst case, once the kernel had gathered all it would. With 2 or 8 % of its pages released, a read took from 161 to 170 ns with this setting as with the default, and from 197 to 207 with `max_ptes_none=0`; without huge pages, some 210. With 30 % released, in one run each, it took 201 instead of 166, and the program held 359 MiB instead of 511. Unverified: a large game on a real machine.
- `/usr` is compressed in blocks of 16 KiB instead of 4. The one of 1,968 MB takes 1,884 instead, and is built no slower. With its partition in memory but nothing decompressed, ten programs started one after the other in 0.66 s instead of 1.0, for as much memory; decompressing libraries for ARM, on an emulated processor, took 0.81 s instead of 1.50. The ten programs also read 148 MB of the disk instead of 160. Single pages read at random read twice as much and keep twice the memory, which the kernel can take back; with blocks of 64 KiB they keep four times as much. Unverified: the time on a real disk or card.
- `/usr` is compressed at level -1 of zstd, the one `mkfs.erofs` 1.9.4 takes when none is named, though it documents 3. Level 3 takes 1,722 MB instead of 1,884, but its update file is of 1,631 MB instead of 1,507: what is compressed well already does not compress again. The slots have a fixed size, while every update is downloaded.
- The index of libraries comes with the image, so no service reads every library at the first start any more. The kernel counts a file for the unit that read it first: some 50 MiB of libraries moved to the compositor and to the shell, whose limits went up, while the whole takes less.
- The pages, the dialogs and the settings that do not show no longer wait in memory: each is made when it opens. At home with sixteen games, drawn by the processor at 1280x800 outside a VM, the shell holds 122 MB of its own instead of 159, and the screen makes 5,272 objects instead of 16,252. The limit of the system went from 540 to 510 MiB with it.
- Unverified on a real machine: how long home takes to come back from there, and whether a game feels it.
- The ARM image needs the package in its container (0050) and a kernel with zram and zstd, which Arch Linux ARM's has.

## What would change it
- A machine so slow that decompressing is felt when home comes back.
- A game that swaps all the time: its pages would then have to stay, with a guaranteed share.

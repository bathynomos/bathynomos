# 0095: The boot loaders of single-board computers come from a table

Status: accepted (2026-12-25). Completes [0050](0050-an-image-for-64-bit-arm.md) and [0059](0059-arm-machines-from-device-trees.md) for the boards with a processor of Rockchip or Allwinner. Not tried on a board.

## Context
The processor of a single-board computer has a small program inside, which reads the next one from a fixed place of the medium: [sector 64](https://github.com/u-boot/u-boot/blob/904d52b8cc8ae5e7983fc2a328a1fde200702c93/doc/board/rockchip/rockchip.rst) for Rockchip; [8 KiB or 128 KiB](https://github.com/u-boot/u-boot/blob/904d52b8cc8ae5e7983fc2a328a1fde200702c93/doc/board/allwinner/sunxi.rst) for the Allwinner H6. That program starts the memory, which differs from board to board, so there is one boot loader per board, while BathynomOS has one image for all ([#337](https://github.com/bathynomos/bathynomos/issues/337)).

U-Boot gives each of these boards UEFI, from where everything is as in 0050. It names the device tree of each of its configurations, and `cargo xtask machines` already knows by their device trees which machines the image has the drivers for.

## Decision
**The image stays one, and the boot loader of a board is a small file beside it**, written on the medium 32 KiB after its start. All of it lies between the partition table, which ends at 17 KiB, and the first partition, which systemd-repart puts at 1 MiB, so no partition moves and other machines do not see it.

- **The place is the same for every board.** The file of an H6 starts with 96 KiB of zeros, since its first place is inside the partition table.
- **For Rockchip, U-Boot is made to fit.** By default its second part is 8 MiB after the first, inside the boot partition. Here it is 256 KiB after it, compressed. The build fails if the whole is larger than 992 KiB, or if it would be unpacked over itself, as the default address of the RK3399 would do.

**The table of boards is written by `cargo xtask machines`** (`image/arm64/single-board/boards`), from the machines expected to start and the configurations of the pinned U-Boot, and `image-arm64` checks it. A new date of the packages, or a new U-Boot, adds its boards: there are 85 today. A configuration without UEFI, as those of some handheld consoles, is left out. What stays by hand is `processors`, a row for each processor. Each boot loader has Linux's device tree of its own board, which it passes on to the system.

**`image/arm64/single-board/build.sh` builds the files**, from pinned commits of U-Boot, the one of the other machines, and of Trusted Firmware-A, with their notices beside them. It is not part of the building of the image, which does not hold them.

**Two processors start from sources alone**, the RK3399 and the H6. On the others of Rockchip (RK3566, RK3568, RK3576, RK3588) a program of Rockchip starts the memory: **it is proprietary**, and its [licence](https://github.com/rockchip-linux/rkbin/blob/3e288fe814e059dd06833495f845cab04ac20a5c/LICENSE) grants everyone the right "to use, copy, distribute the Software", if its notices stay. It is included unmodified, with the licence. The rest comes from sources there too.

**The small second processor of the RK3399 is compiled for by Clang and LLD**: Arch Linux ARM has no GCC for it. A patch of its linker script, to be sent to Trusted Firmware-A, allows it. Its code changes the speed of the memory and puts the machine to sleep; it does not take part in the start.

**USB first, then the SD card, then the internal storage**, without a keyboard or a picture, as on the other machines. No settings are kept, nor read from those another U-Boot left.

**The installer copies the boot loader** to the disk it installs on (`bathynomos-boot-loader@.service`), since systemd-repart copies partitions only, and erases the rest. It takes that of the medium, which is by construction the one of this board. If the medium has none, because the board started from a U-Boot of its own, it puts back the one of the disk. If the installation fails, the boot loader goes back only where the disk was erased: until then, the disk may hold another system. It takes only a boot loader of BathynomOS, which ends with a mark: any other may go on inside a partition, and would not start once that is erased.

**A board with a U-Boot in its SPI flash needs none of this**, if that one gives UEFI: Rockchip's processors [look there first, then on the eMMC, then on the SD card](https://wiki.pine64.org/wiki/RK3399_boot_sequence). BathynomOS does not write to that memory: a mistake there needs tools to repair.

**An update does not touch the boot loader**, as 0050 says.

## What was tried
- **Eight boot loaders were built**, on x86-64: RockPro64, Pinebook Pro and ROC-RK3399-PC-PLUS (RK3399), Orange Pi 3 (H6), Orange Pi 3B (RK3566), NanoPi M5 (RK3576), ROCK 5B+ and NanoPC-T6 (RK3588). They take from 803 to 937 KiB of the 992. The 77 others are not built yet, and no workflow builds them: some may not fit.
- `mkimage` and `dumpimage` of U-Boot recognise their parts, where the first one looks for the second: the start of the memory and SPL, then U-Boot, Trusted Firmware-A and the device tree.
- **On a disk made by systemd-repart from the partition files of an installed one**, the first partition starts at 1 MiB, after the end of the largest, which leaves the table as it was.
- **The configurations of all 85 boards** were made, not compiled: each has every option that BathynomOS asks for, which the build checks.
- **The commands of the installer**, on disk images: a boot loader on the medium replaces that of the disk, one on the disk alone comes back after the partitions are made, one that is not of BathynomOS is not copied, and none leaves a blank. The units themselves have not run.
- **The start-up commands**, in a U-Boot built for QEMU's 64-bit machine with the same options: systemd-boot starts from the USB drive before the internal one, and from the internal one if the USB drive holds no boot loader.
- **The code of the RK3399's second processor**, by reading its first bytes: the table of its entry points is right.

**No boot loader has run**: QEMU has none of these processors. Whether the memory starts, the drives are found and the installer's copy starts a board is unknown.

## Alternatives rejected
- **The first partition at 16 MiB**, as other systems do for Rockchip: the disks of every machine would change for a few boards.
- **One file for each configuration of U-Boot**, which finds out the version of the board by itself: with the device trees of three boards, that of the ROCK 5B did not fit.
- **U-Boot's second part as a file of the boot partition**: one file per board in the image of everyone, that must match the first part of the same build.
- **One image per board**: 0050 refuses one per family.
- **The boot loaders in the image**, for the installer to choose by the device tree: tens of megabytes on every machine, for what the medium already has.
- **A GCC for the second processor of the RK3399**, built for the purpose: a compiler to keep for 1.5 KB of code.

## Consequences
- **The first start is from an SD card**, or an eMMC written on another machine: these processors do not start from a USB drive by themselves. Once the board has its boot loader on the eMMC, or in its SPI flash, the installer works from USB.
- **A disk with another system's boot loader loses it.** If the board started from that one, it needs an SD card with the boot loader of BathynomOS to start again. So does a board that loses its power while the installer writes its disk.
- **The Tanix TX6 starts from its SD card or its internal storage only**: its U-Boot does not drive its USB ports.
- **An installation on an NVMe drive or a USB drive does not start alone**: the card or the eMMC that holds the boot loader has to stay.
- **A system already on the eMMC of a Rockchip board starts before the card.** It has to be erased first, or the eMMC switched off if the board has a way to.
- **On the few Rockchip boards whose device tree counts the SD card first**, U-Boot looks at the eMMC before the card. It matters when both hold BathynomOS.
- **A board with an H6 does not sleep**: U-Boot says that this needs one more program, for a third kind of processor, which is left out.
- **The build needs `lld`, `llvm`, `swig`, `python-setuptools` and `python-pyelftools`** in the container of packages, beside what U-Boot already needs.
- **Releases do not carry these files yet.** `cargo xtask installer --boot-loader <file>` puts one on a medium.
- **Allwinner's H616 is not covered**: its second place is 256 KiB, and its graphics are not there yet. The H700 has an image and boot loaders of its own ([0069](0069-a-family-with-a-kernel-of-its-own.md)). Amlogic's processors are not looked into.

## What would change it
- A first board where the memory, the card or the USB ports do not start.
- Boards sold with UEFI in their SPI flash, which would make this unnecessary for them.

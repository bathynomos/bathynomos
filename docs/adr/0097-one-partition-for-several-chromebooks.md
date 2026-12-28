# 0097: One partition starts the Chromebooks of several processors

Status: accepted (2026-12-25). Completes [0082](0082-how-a-chromebook-starts.md) and the families of [0050](0050-an-image-for-64-bit-arm.md). Not tried on a machine.

## Context
[0082](0082-how-a-chromebook-starts.md) starts the Chromebooks with a Snapdragon 7c through U-Boot, in a partition that their firmware reads. [The list of machines](../arm-machines.md) has other ChromeOS machines whose parts all have a driver: those with a Rockchip RK3399 (Bob, Kevin, Scarlet), a MediaTek MT8183 (Kukui, Jacuzzi) and a MediaTek MT8186 (Corsola). Each processor needs its own U-Boot, there is one image for all, and the firmware reads one partition.

What the firmware does was read in depthcharge, in the branch of each machine: [`gru`](https://chromium.googlesource.com/chromiumos/platform/depthcharge/+/refs/heads/firmware-gru-8785.B/src/boot/fit.c) (Bob and Kevin), [`scarlet`](https://chromium.googlesource.com/chromiumos/platform/depthcharge/+/refs/heads/firmware-scarlet-10388.B/src/boot/fit.c), [`kukui`](https://chromium.googlesource.com/chromiumos/platform/depthcharge/+/refs/heads/firmware-kukui-12573.B/src/boot/fit.c), [`corsola`](https://chromium.googlesource.com/chromiumos/platform/depthcharge/+/refs/heads/firmware-corsola-15194.B/src/boot/fit.c) and [`trogdor`](https://chromium.googlesource.com/chromiumos/platform/depthcharge/+/refs/heads/firmware-trogdor-13577.B/src/boot/fit.c).

- **The image is a FIT**: kernels, device trees, and configurations that each join one of both. The firmware takes the configuration whose tree has the machine's name, with its revision and its variant (`google,krane-sku176`), then the kernel that this configuration names. Several kernels are allowed.
- **The firmware of Bob and Kevin is the strictest**: it asks for one name only (`google,kevin-rev6`), reads it in the tree and not in the configuration, and passes over a compressed tree.
- **A kernel is started at an address that the firmware chooses**, a multiple of 2 MiB to which it adds the offset in the header of the kernel, with the MMU off and the device tree in `x0`. The firmware writes in that tree the memory it does not keep for itself.
- **The image is read into 32 MiB of memory on the RK3399**, the smallest of all.

## Decision
**The partition holds one image with one U-Boot for each processor**, and the device trees of all their machines. It stays 16 MiB, 10 of them used.

- **`cargo xtask chromebook-fit` writes the description of the image**, since `mkimage -f auto` knows a single kernel. It keeps to what the oldest firmware reads: trees that are not compressed, and no name outside them. It gives no default, so that the firmware refuses a machine it does not know rather than start the U-Boot of another. It fails if a name is in the trees of two processors: whichever tree the firmware then takes, its U-Boot is the right one. It also fails if the header of a U-Boot asks for an offset, which would put it out of the memory.
- **`image/arm64/chromebook/build.sh` builds each U-Boot** from the same commit, with the same patches, options and start-up commands. A family is one line there.
- **U-Boot gets an option, `CHROMEBOOK_CHAINLOAD`**, for a U-Boot that starts in place of a kernel: position independent, with the header of a kernel, and with the device tree and the memory that the firmware passes. The Snapdragon does not use it: U-Boot has all of it there, but for the offset in the header, which a patch of [0082](0082-how-a-chromebook-starts.md) corrects.
- **What the firmware set up stays as it is**: the memory, the supplies, the pins and the power domains. U-Boot has no driver for some of these, and is built without the others.

| Processor | What U-Boot needed | State |
|---|---|---|
| Snapdragon 7c | [0082](0082-how-a-chromebook-starts.md) | In the partition |
| RK3399 | Nothing but the option. The drivers are those of U-Boot for Bob and Kevin | In the partition |
| MT8183 | The option, and a table: U-Boot numbered the clocks otherwise than Linux's device trees, and would have taken one for another | In the partition |
| MT8186 | A driver for its clocks | Not started, see below |

**The device trees are those of Linux**, without what U-Boot adds to its own for the RK3399: Linux gets the same tree, and that addition switches on the memory controller's driver.

**MT8186 is to follow the same way, and is not done.** U-Boot does not know this processor. What the storage and USB of Corsola use, from Linux's `mt8186.dtsi` and U-Boot's drivers at v2027.01-rc5:

| Part | MT8183 | MT8186 |
|---|---|---|
| Storage (`mtk-sd`) | There | There, as the MT8183's, which the tree also names |
| USB (`mtu3`, `xhci`, `tphy`) | There | There, by their generic names |
| Clocks | There | **Missing**: `apmixedsys`, `topckgen` and `infracfg_ao`. In Linux, three files of tables (about 1200 lines) for functions that U-Boot has |
| Pins | Missing, set by the firmware | Missing, set by the firmware, but for the supply of the USB port |
| Power domains | Missing, left to the firmware | The same |
| PMIC and its bus | Missing, left to the firmware | The same |
| Watchdog | Missing, stopped by the firmware | The same |

The firmware gives Corsola's USB port its supply with a pin, `AP_XHCI_INIT_DONE`, and only when it uses USB itself. Without a driver for the pins, U-Boot would find a USB drive only if the firmware was started from one, and the internal storage otherwise. The clocks are therefore the first step, the pins the second.

## What was tried
- **The whole image is built and verified**: 79 device trees, three U-Boots, 10 MiB. `futility vbutil_kernel --verify` accepts it, and `dumpimage` reads it. It was cross-compiled on x86-64, not in the image's build.
- **The choice of the configuration**: the rules of the four generations, written again from their source, were run on the image for each of the 220 names in its trees. None gave the U-Boot of another processor.
- **The U-Boots of the RK3399 and of the MT8183 start as the firmware starts them**, in a VM of QEMU: at an address they are not built for, in EL2, with a device tree in `x0` and a memory in two parts. Each moves to the larger part and starts systemd-boot from a disk. For this they were built with the VM's serial port and disk, and that of the RK3399 with another address to read files at, since the VM has no memory at the usual one. This found a buffer of the RK3399 at a fixed address, now left out.

The address of each U-Boot was not computed in these trials, and the header of the Snapdragon's was wrong then. The build checks it since.

**Nothing of it has run on a Chromebook**, and no driver of these processors has run at all: clocks, storage and USB are compiled and read, not tried. That the firmware leaves the supplies, the pins and the domains on is read in the sources of [coreboot](https://chromium.googlesource.com/chromiumos/third_party/coreboot/), not seen.

## Alternatives rejected
- **A small Linux that starts the real one with `kexec`**, in place of U-Boot. It would have every driver, but another kernel to build and update, and a program of ours to choose the system, count its attempts and start it, which [0008](0008-no-in-house-privileged-code.md) keeps out: systemd-boot does all of it, and needs UEFI. It is the way back if the drivers of a processor fail.
- **Waiting for the drivers in U-Boot**: on 2026-12-24 its branch `next` has nothing for the MT8186 either.
- **One partition for each processor.** The image and the installer would carry them all, for the same result.
- **A compressed U-Boot**: every generation accepts it, and the partition has the room without it.

## Consequences
- **[0082](0082-how-a-chromebook-starts.md) holds for all of them**: developer mode, the warning of the firmware, nothing on the screen before BathynomOS.
- **Bob before its revision 4 and Kevin before its revision 6 do not start**: Linux has no device tree with their names.
- **A USB 3 drive on an RK3399 may be read at USB 2 speed**, depending on the side its plug is on: U-Boot does not know that side.
- **A new U-Boot can break one family and not the others**, and the VM of the nightly test shows neither. Each raise of its commit needs the checks above.
- **The patches are to be sent to U-Boot**, as those of 0082.

## What would change it
- A machine where U-Boot finds neither USB nor the storage: its family leaves the partition, or gets the missing driver.
- The images reach 16 MiB: the kernels are compressed first.

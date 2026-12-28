# 0067: A Raspberry Pi 4 starts through U-Boot

Status: accepted (2026-12-24). Completes [0050](0050-an-image-for-64-bit-arm.md) for the Raspberry Pi 4, 400 and Compute Module 4. Not tried on a machine.

## Context
The firmware of these machines looks for a FAT partition, reads `config.txt` there, and starts the program that this file names with a device tree. The boot partition of the image should be one it accepts: by [its release notes](https://github.com/raspberrypi/rpi-eeprom/blob/master/firmware-2711/release-notes.md), it reads GPT and takes an EFI system partition.

## Decision
**The files of the firmware and U-Boot go in the boot partition**, beside systemd-boot, on the medium and on an installed disk. Other machines ignore them, so there is still one image, and everything after U-Boot is what 0050 describes.

- **`image/arm64/raspberry-pi/build.sh` builds U-Boot** from the same commit as for the Chromebooks ([0082](0082-how-a-chromebook-starts.md)), without a patch, and fetches `start4.elf` and `fixup4.dat` from the repository of Raspberry Pi, at a pinned commit.
- **These two files are not free software.** Broadcom's licence lets anyone redistribute them unmodified, for use with these machines. None starts without them, as with the firmware of a GPU.
- **The device trees are Linux's**, from U-Boot's copy: `upstream_kernel=1` makes the firmware [look for them by Linux's names](https://www.raspberrypi.com/documentation/computers/legacy_config_txt.html), first in a directory `upstream/`, then beside the rest, where they are. It completes the one of the machine with its memory and its addresses, and U-Boot passes it on.
- **USB first, then the SD card, then an NVMe drive**, so that the installer starts on a console that already has BathynomOS.
- **Nothing is shown before BathynomOS**: U-Boot is built without its display driver, and the firmware without its splash screen.
- **An update does not touch these files**, as 0050 says of every boot loader.

## What was tried
In QEMU's Raspberry Pi 4, which has an SD card and USB 2, but neither the firmware, PCI Express, the USB 3 ports behind it, nor the display. These trials were made by hand, and no scenario repeats them:

- A disk made by systemd-repart with the partition files of the image has the files where the firmware looks for them.
- U-Boot, with its commands and the device tree of Linux, finds systemd-boot, which starts the kernel of the image, up to the first program: from the USB drive when both it and the SD card hold BathynomOS, whether the drive calls itself removable or not, and from the card alone. Linux knows the machine by its name and has the services of UEFI.

**The firmware itself has not run**: that it accepts the partition and the names of the device trees comes from its documentation and its release notes. Nor have U-Boot's drivers for PCI Express and USB 3, which starting from a USB drive needs, or anything of the display.

## Alternatives rejected
- **[The UEFI firmware of the community](https://github.com/pftf/RPi4)** in place of U-Boot: it describes the machine by ACPI unless told otherwise, and limits the memory to 3 GB by default, both changed in a menu that needs a keyboard.
- **Linux started by the firmware**, as Raspberry Pi OS does: neither systemd-boot nor its counted attempts, so another path for the updates.
- **The kernel of Raspberry Pi**: a second kernel, for one family.

## Consequences
- **The machine's own boot loader chooses first**, the SD card before USB unless its settings were changed. A card with another system starts that one, not the installer on the USB drive: it has to be taken out, or erased.
- **A machine whose own boot loader is older than September 2020 does not read the partition.** It is updated once, with Raspberry Pi's tool.
- **The interface at 4K is unverified**: the device tree keeps 64 MB of memory for what the display reads, and a picture in 4K takes 32.
- **The Raspberry Pi 5 is not covered**: its kernel driver for the memory of the display is missing ([list](../arm-machines.md)).

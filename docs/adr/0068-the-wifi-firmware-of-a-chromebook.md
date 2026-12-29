# 0068: The Wi-Fi of a Snapdragon 7c Chromebook takes its firmware from ChromeOS

Status: accepted (2026-12-25). Completes [0082](0082-how-a-chromebook-starts.md). Not tried on a machine.

## Context
The Wi-Fi of these machines runs on the processor of the modem, which they have even when they cannot use a mobile network. The kernel gives this processor two files, `mba.mbn` and `qdsp6sw.mbn`, that are not in linux-firmware. No licence lets BathynomOS ship them. ChromeOS has them, and it is on the machine until BathynomOS erases it. A BathynomOS whose installer kept them has them too.

## Decision
**The installer copies the two files, and those beside them, from ChromeOS to the boot partition of the new system**, with systemd alone.

- **`bathynomos-chromeos-firmware@.service` runs before the disk is erased.** It mounts a system partition of ChromeOS, read-only and for itself alone, and copies the files to memory. ChromeOS has two of these partitions: the second serves if the first does not have the files. Then systemd-repart puts them in the boot partition, as it does with the boot loader.
- **Without ChromeOS, they come from the BathynomOS that is being replaced.** `bathynomos-installed-firmware@.service` copies them in the same way from the boot partition of the chosen disk, which a udev rule names after the disk.
- **In the boot partition**, because a factory reset and an update leave it alone.
- **`rmtfs`, built from its sources with the image, starts the processor** and gives it its settings. udev starts it on a machine with such a processor, if the installer kept the files. The settings are those of the mobile network, and are left empty.
- **The kernel looks for a firmware in the boot partition first**, from the moment `rmtfs` starts, through its own setting (`firmware_class.path`). The system partition stays read-only.
- **Settings says why there is no Wi-Fi.** On a machine whose device tree asks for these files, and that lacks them, udev also starts `bathynomos-wifi-lacks-files.service`, which leaves a mark in `/run/bathynomos-wifi`. The shell follows that mark, so it knows of no machine ([content.md](../design/content.md#wi-fi-without-its-files)).

## What was tried
In a small VM for x86-64, without the condition on the device tree: from a disk with the partition names of ChromeOS and a file system marked as never to be written, the files are copied, the disk is then erased and partitioned again, and they are in its boot partition, unchanged. The same with a damaged first partition. The installation goes on without them if neither partition has them. The service of `rmtfs` starts only when their directory is there, and sets the kernel up; a script stood in for `rmtfs` itself.

In the same VM, on 2026-12-27, with the recovery image that Google publishes for these machines (16868.39.0) as the disk: the files of its first partition are in the new boot partition, unchanged. BathynomOS installed again over that disk keeps them. It takes them from ChromeOS instead if another disk has it, and goes on without them if the old boot partition is damaged or does not have them.

The recovery images of both families of these machines, `trogdor` and `strongbad`, have the files where the kernel asks for them, for the models with and without a mobile network. The two images have the same files.

**No Chromebook was tried**: neither the condition on its device tree, nor the udev rule that starts `rmtfs`, nor `rmtfs` and the Wi-Fi.

## Alternatives rejected
- **The copy that [postmarketOS](https://postmarketos.org) uses**, from the repository of one person, under the licence "proprietary".
- **Fetching ChromeOS's recovery image from Google**, over a wired connection. It has the files, for up to 1.7 GB, but [Google's terms](https://policies.google.com/terms) do not allow copying a part of its software. The player who puts ChromeOS back with Google's tool uses that image as it is meant to be.
- **The package of Arch Linux ARM**, `rmtfs-git`: it is what upstream had on the day of its build, and its recipe does not say which commit, so its sources could not be published ([0074](0074-the-sources-of-what-the-images-contain.md)).

## Consequences
- **The files are lost if ChromeOS was erased without BathynomOS keeping them**: by another system, by a BathynomOS from before this record, or by an installation that is cut short once the disk is erased, since they are then only in memory. ChromeOS has to be put back first, with Google's recovery tool, or a USB adapter used.
- **Only the chosen disk is searched for a BathynomOS to replace.** One on another disk keeps its files, and the new system goes without.
- **A model that can use a mobile network is less certain**: it asks for another version of the two files, which is copied too, but its settings are not read. BathynomOS has no use for that network.

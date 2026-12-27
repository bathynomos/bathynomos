# 0068: The Wi-Fi of a Snapdragon 7c Chromebook takes its firmware from ChromeOS

Status: accepted (2026-12-25). Completes [0082](0082-how-a-chromebook-starts.md). Not tried on a machine.

## Context
The Wi-Fi of these machines runs on the processor of the modem, which they have even when they cannot use a mobile network. The kernel gives this processor two files, `mba.mbn` and `qdsp6sw.mbn`, that are not in linux-firmware. No licence lets Hearth ship them. ChromeOS has them, and it is on the machine until Hearth erases it.

## Decision
**The installer copies the two files, and those beside them, from ChromeOS to the boot partition of the new system**, with systemd alone.

- **`hearth-chromeos-firmware@.service` runs before the disk is erased.** It mounts a system partition of ChromeOS, read-only and for itself alone, and copies the files to memory. ChromeOS has two of these partitions: the second serves if the first does not have the files. Then systemd-repart puts them in the boot partition, as it does with the boot loader.
- **In the boot partition**, because a factory reset and an update leave it alone.
- **`rmtfs`, built from its sources with the image, starts the processor** and gives it its settings. udev starts it on a machine with such a processor, if the installer kept the files. The settings are those of the mobile network, and are left empty.
- **The kernel looks for a firmware in the boot partition first**, from the moment `rmtfs` starts, through its own setting (`firmware_class.path`). The system partition stays read-only.

## What was tried
In a small VM for x86-64, without the condition on the device tree: from a disk with the partition names of ChromeOS and a file system marked as never to be written, the files are copied, the disk is then erased and partitioned again, and they are in its boot partition, unchanged. The same with a damaged first partition. The installation goes on without them if neither partition has them. The service of `rmtfs` starts only when their directory is there, and sets the kernel up; a script stood in for `rmtfs` itself.

**No Chromebook was tried**: neither where ChromeOS keeps these files, which comes from the names its kernel asks for, nor the udev rule, `rmtfs` and the Wi-Fi.

## Alternatives rejected
- **The copy that [postmarketOS](https://postmarketos.org) uses**, from the repository of one person, under the licence "proprietary".
- **Fetching ChromeOS's recovery image from Google**, over a network that this machine lacks.
- **The package of Arch Linux ARM**, `rmtfs-git`: it is what upstream had on the day of its build, and its recipe does not say which commit, so its sources could not be published ([0074](0074-the-sources-of-what-the-images-contain.md)).

## Consequences
- **The files are lost if Hearth is installed again over Hearth**, or if ChromeOS was erased before. ChromeOS has to be put back first, with Google's recovery tool, or a USB adapter used.
- **A model that can use a mobile network is less certain**: it asks for another version of the two files, which ChromeOS may keep elsewhere, and its settings are not read. Hearth has no use for that network.

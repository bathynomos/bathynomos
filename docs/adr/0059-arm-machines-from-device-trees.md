# 0059: The ARM machines are found in Linux's device trees

Status: accepted (2026-12-24). Amends [0050](0050-an-image-for-64-bit-arm.md): a family no longer brings its drivers. No machine tried yet.

## Context
0050 adds machines by families, each with its graphics drivers in the initrd and its firmware, chosen by hand. Most of that can be read: Linux publishes a device tree for each machine, which names every device and what it depends on, and a kernel lists the devices that its drivers are for. Support should grow with Linux, not with our own work ([#337](https://github.com/bathynomos/bathynomos/issues/337)).

## Decision
**`cargo xtask machines` reads the packages of the kernel and of its firmware.** For each device tree it takes the storage, the USB ports, the display and the GPU, follows what they need (bus, clocks, supplies, PHYs, power domains, pins, the other end of a video link, the devices that a driver creates for another), and looks for a driver of each. All of the display must have one, but a single working storage and USB port are enough. A GPU without OpenGL ES 3, or without the firmware that its device tree names, does not count.

It writes two files, kept in the repository:

- **The modules of the initrd**, `image/mkosi.conf.d/arm64/mkosi.conf.d/machines.conf`: all those that a covered machine needs, so the image is still one for all.
- **[The list of machines](../arm-machines.md)**, with what the others lack when it is a single thing, how many are left out for want of a part, and what [sound](#sound) to expect.

`image-arm64` checks that both are those of the packages. At each new date, running the command and reading the difference tells which machines were gained or lost.

**A machine of the list is "expected to start", never "supported"**, until someone tries it. A driver that exists may not work.

**What stays by hand is how the machine starts.** One with UEFI, or with a U-Boot in its own memory, needs nothing from BathynomOS but, for the first, its device tree. The others need a boot loader, as in [0082](0082-how-a-chromebook-starts.md).

**The firmware of every GPU is in the image**: 7 MB for Qualcomm's, out of 593, and the package that holds that of Mali's, 49 MB, all before compression. The initrd holds only what the modules declare. `msm` declares nothing, and loads its firmware when a program first opens the GPU, by when `/usr` is there.

## Sound
Many sound cards of these machines stay silent, or keep playing on the speakers with headphones plugged in, unless `alsa-ucm-conf` has a profile for them. So the command also reads that package, and tells for each machine of the list what its best sound card can be expected to do. No machine is left out for want of sound.

- **The parts of the card** are looked for as the others: the card, both ends of its links, its amplifiers and what they need, and the firmware that the device tree names for the signal processor, with its topology on the Qualcomm machines that load one.
- **The profile is found as at run time**, by the names of the card. The device tree gives one, as a property that each driver reads ([`snd_soc_of_parse_card_name`](https://github.com/torvalds/linux/blob/v7.4/sound/soc/soc-core.c)). The driver may give the other, or it is the same one, cut to 15 characters. How each driver does it is a table in `xtask/src/machines/sound.rs`.
- **The jack switches the sound by itself** when the profile has speakers, headphones and the control of their jack. A generic card has that control only if its device tree tells which pin the jack closes.
- **HDMI and DisplayPort need no profile**, except on Amlogic, where switches lead to them too.

**The image corrects the profiles** with the patches of `image/arm64/alsa-ucm-conf`, each to be sent to `alsa-ucm-conf`, and the command reads the result. None is in its main branch of October 2026:

- **Snapdragon 7c Chromebooks**: the jack, and every version of the codec ([0082](0082-how-a-chromebook-starts.md)).
- **MediaTek MT8183 Chromebooks**, 23 machines: the jack, and the version with a DA7219 and a MAX98357A, which had no profile. The speakers no longer keep playing with headphones plugged in: the profile switched them on at the start, outside of any device.
- **Amlogic boards that name their card `P230-Q200` or `LIBRETECH-PC`**, 10 machines: the profile of a board with the same links, for HDMI and the analog output.
- **A profile is also looked for by the short name of the card.** Linux replaces the long one by the names in the [DMI tables](https://github.com/torvalds/linux/blob/v7.4/sound/soc/soc-core.c) of the firmware, if there are some. U-Boot [makes them from the device tree](https://github.com/u-boot/u-boot/blob/master/lib/smbios.c), so a machine that it starts lost a profile known by the name of the card, those of the Snapdragon 7c among them.

**The largest gaps left are drivers that the kernel of Arch Linux ARM leaves out**, reasons for the kernel of [0045](0045-one-kernel-with-a-tracked-series.md): the audio clocks of Amlogic (`COMMON_CLK_AXG_AUDIO`), without which 35 machines have no sound at all, HDMI included, and the sound of the MT8186, 17 Chromebooks. After the first, the same Amlogic machines will need a profile, which nobody has written.

## What was tried
- **The command finds the list made by hand** for the Chromebooks with a Snapdragon 7c: `msm`, `qcom-refgen-regulator`, `parade-ps8640` and `panel-edp`, and nothing else.
- It reads the 1623 device trees of Linux 7.4 in a minute.
- It gives the Raspberry Pi 4 its three modules, and tells that the panel of the RG353P has no driver.
- **The sound profiles of the MT8183**, in an x86-64 VM with PipeWire 1.6.12 and WirePlumber, on a simulated card with the same controls: plugging headphones in moves the sound from the speakers to them and the microphone to that of the headset, and back, with the switches of the profile set as they should. On a tablet without headphones, only the speakers show. That these controls carry the sound on a real machine is read in Linux's sources, not tried.
- **The search by the short name**, there too: a card with another long name gets its profile with the patch, and none without. That U-Boot is what changes the long name is read in the sources of both.
- **The Amlogic profile**, there too: it loads and sets the switch to HDMI. Its sound was not tried.

## What it gets wrong
- **It asks for a driver of each device in the way, not for a working one.** It misses what a device tree does not say, such as the USB hub of the Snapdragon 7c, which Linux switches off.
- **Some drivers do not declare their devices.** A device named in a module, or in the kernel itself, is then taken as driven by it.
- **A machine without a node for its storage is taken to have an NVMe drive** if it has a PCI Express bus: a device tree does not tell what is on it.
- **Parts are found by the name of their node**, which makers choose. The number of machines left out shows when a name is missed.
- **The firmware that a driver chooses by itself is not checked**, only the one that the device tree names, and the topology of a sound card.
- **The conditions of a sound profile are not evaluated**: it is taken to have all that one of them may bring. On a laptop with a Snapdragon X, they read the maker's name in its firmware.
- **The jack that a profile names is not compared** with the one that the driver makes: with another name, the sound would not switch.
- **What a sound card plays on is often not told.** Many device trees name only the codec: the report leaves the outputs empty.

## Alternatives rejected
- **Every module in the initrd**: 200 MB, loaded at each start and written with each update.
- **An initrd that finds the modules on the running machine**, as those of installed systems do: the image is built before the machine is known.
- **A list by family, written by hand**: what this replaces.

## Consequences
- **The initrd holds the graphics drivers of all these machines**, and grows with the list. Its size is read in the first image, and the start of the others must not suffer from it.
- **Options that the kernel lacks cost whole families**: they show as missing drivers, and are reasons for the kernel of [0045](0045-one-kernel-with-a-tracked-series.md).

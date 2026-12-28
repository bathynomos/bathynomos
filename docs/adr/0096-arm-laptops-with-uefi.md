# 0096: The kernel image gives an ARM laptop its device tree

Status: accepted (2026-12-25). Completes [0050](0050-an-image-for-64-bit-arm.md) for the machines with UEFI, and [0059](0059-arm-machines-from-device-trees.md). Not tried on a machine.

## Context
The laptops with a Snapdragon 8cx Gen 3 or X start systemd-boot by themselves, as a PC does. Their firmware describes the machine to Windows, through ACPI. Linux needs a device tree, which this firmware does not give.

The same kernel image starts Chromebooks and the Raspberry Pi 4, where U-Boot gives a device tree that it has completed, and the VM of the tests, which has none and needs none.

## Decision
**The kernel image holds the device trees of these laptops, and systemd-stub chooses.** It takes the maker, the model and the like from the firmware's tables, computes identifiers from them, and looks them up in a list that systemd keeps for these machines (`/usr/lib/systemd/boot/hwids`). ukify puts the list in the image without being asked, and mkosi the trees, with `Devicetrees=`.

**`cargo xtask machines` finds which.** A machine is one of them if 0059 expects it to start and systemd's list names it. The command writes two lists in `image/arm64/laptops`: the device trees, and the firmware that all their devices ask for. `mkosi.postinst.chroot` keeps those files, beside the firmware of the GPUs and of the sound. `image-arm64` checks the lists against the packages. Today: the ThinkPad X13s, the two ThinkPad T14s Gen 6, the Yoga Slim 7x, the XPS 13 9345, and two development machines of Qualcomm.

**The firmware of their sound and battery is in the image**: 123 MB, about 65 MB once compressed. One processor, the ADSP, runs the sound, the battery and the side on which a USB-C cable is plugged in, with a file that each maker signs. All come from linux-firmware. They are proprietary, under licences that let them be redistributed (`LICENSE.qcom` and others, kept in the image).

**Three options are on the command line of every ARM machine** but those with an image of their own ([0069](0069-a-family-with-a-kernel-of-its-own.md)), because a kernel image has one for all:

- `clk_ignore_unused`: Linux stops the clocks that no driver has asked for before the initrd, so before the modules that need them. Fedora [asks for it](https://fedoraproject.org/wiki/Snapdragon_WoA_Laptop_Install) on all these laptops, and the kernel's developers [have no fix yet](https://lkml.iu.edu/2603.2/03749.html).
- `arm64.nopauth`: the X13s [does not start](https://bugzilla.redhat.com/show_bug.cgi?id=2443936) without it.
- `systemd.tpm2_wait=no`: the firmware announces a TPM that Linux cannot drive, and the start would wait 90 seconds for it.

**The installer and the self-test drive leave the ADSP stopped** (`modprobe.blacklist=qcom_q6v5_pas`). Its start resets the USB ports of an X13s, and both run from a USB drive. The report of the self-test drive therefore says nothing of the sound and the battery of these laptops. This was still [reported](https://bugzilla.redhat.com/show_bug.cgi?id=2443936) in March 2026.

## Who gets which device tree
Read in systemd 263, the version of the image ([`pe.c`](https://github.com/systemd/systemd/blob/v263/src/boot/pe.c), [`devicetree.c`](https://github.com/systemd/systemd/blob/v263/src/boot/devicetree.c), [`chid.c`](https://github.com/systemd/systemd/blob/v263/src/boot/chid.c)):

| The firmware | The machine gets |
|---|---|
| Gives a device tree whose first `compatible` is that of none in the image | The one it was given. The list of machines is not even read |
| Gives one whose first `compatible` is that of a tree in the image | **That of the image.** What the firmware completed is lost, but for what U-Boot can add again (`EFI_DT_FIXUP_PROTOCOL`) |
| Gives none, and the machine is in the list with its tree in the image | That of the image |
| Gives none, otherwise | None: Linux uses ACPI |

So **the tree of a machine that BathynomOS starts through U-Boot must never be in this image**. None is: systemd's list names no Chromebook of 0082 and no Raspberry Pi. And there must never be a single tree: mkosi would then give it to every machine. The command refuses to write such a list.

With both a device tree and ACPI, Linux [takes the device tree](https://github.com/torvalds/linux/blob/v7.4/arch/arm64/kernel/acpi.c).

## What was tried
In QEMU, with the systemd-stub and the kernel of the packages. The kernel image was made by ukify 262 with six device trees and the whole list.

| Firmware | It says it is | Result |
|---|---|---|
| Usual UEFI, ACPI | Nothing | No device tree, ACPI, up to user space |
| Usual UEFI, ACPI | An unlisted Lenovo | The same (with two trees in the image) |
| Usual UEFI, ACPI | An X13s, a Yoga Slim 7x, an XPS 13 | Linux names the right machine, then stops: these trees do not describe QEMU |
| Usual UEFI with its own device tree | An X13s | Keeps its own, up to user space |
| U-Boot | An X13s | Keeps the one of U-Boot, up to user space |
| U-Boot, given a tree with the `compatible` of a Raspberry Pi 4, then of a Chromebook | Nothing, then an X13s | Keeps it, up to user space |

Three more, with copies of QEMU's own tree under another name:

- Under the `compatible` of the X13s, it is chosen over ACPI and starts up to user space.
- The same through systemd-boot, which starts the profile of an installer: the profile gets the device tree too.
- Under the `compatible` that U-Boot gives, it replaces U-Boot's, as the sources say.

mkosi 27.1 reads the configuration, and its own function finds the trees where the image has them. The steps of `mkosi.postinst.chroot` that copy the trees and the firmware were run on the package, but not the script as a whole.

**Not tried**: any laptop, the whole image with this change, the T14s in QEMU, and what the three options do.

## Alternatives rejected
- **The device trees of every machine of 0059 in the kernel image**: they would replace those that U-Boot completes.
- **An entry of systemd-boot with a `devicetree`**: one for all machines, and not used with Secure Boot.
- **Lists of our own** for machines that systemd does not name: the other published list, [Ubuntu's](https://github.com/ubuntu/stubble), names no other ARM machine.
- **`efi=noruntime`**, which Fedora also gives to the X13s: it hides the variables by which every other machine confirms an update ([0028](0028-updates-and-installation-by-systemd.md)).
- **`pd_ignore_unused`**, in older guides: Linux 7.4 [keeps power domains on](https://github.com/torvalds/linux/blob/v7.4/drivers/pmdomain/core.c) until their users are there, and Fedora no longer asks for it.

## Consequences
- **Every ARM machine may draw more power**, a Chromebook on its battery too, since clocks that nobody uses stay on. By how much is unverified. The option goes when Linux no longer needs it.
- **The kernel loses pointer authentication**, a protection, on the ARM machines that have it.
- **The X13s needs a setting of its firmware**: "Linux Boot", without which the firmware's own services [fail](https://github.com/jhovold/linux/wiki/X13s). Such a firmware may give a device tree; that of the image then replaces it.
- **Confirming an update depends on variables of the firmware.** Linux reads them on these laptops through a driver that lists each machine, and lists them all. Whether the variable that counts the attempts is among them is unverified. If not, an update would go back after three starts.
- **From a USB drive, a trial without installing starts the ADSP**, and may lose the drive on an X13s.
- **A T14s may not start.** [Its page](https://github.com/jhovold/linux/wiki/T14s) names a model with 64 GB of memory that starts only without the upper half, a fault of the firmware that can keep systemd-boot from starting the kernel unless the drive is chosen in the F12 menu, and `efi=noruntime` as needed there too. Whether each still holds with Linux 7.4 is unverified, and BathynomOS works around none.
- **The XPS 13 decodes no video on its own processor**: linux-firmware lacks its file, `qcvss8380.mbn`.
- **Wi-Fi and Bluetooth may change address** at each start on an X13s, which breaks pairing. Its Bluetooth may need an address set by hand.
- **The speakers have no active protection in Linux yet.** [A developer of their support](https://github.com/jhovold/linux/wiki/T14s) advises a low volume on the T14s. The drivers of these sound cards [cap the volume](https://github.com/torvalds/linux/blob/v7.4/sound/soc/qcom/x1e80100.c) until then.
- **Other laptops lack the firmware of their GPU**, which their maker signs and does not publish. [The list of machines](../arm-machines.md#one-step-away) names each file. Fedora copies them from the machine's Windows, as [0068](0068-the-wifi-firmware-of-a-chromebook.md) does from ChromeOS: a way to study.
- **Some have UEFI and a device tree but are not in systemd's list**, such as Qualcomm's X1E80100 QCP and IoT kits: they start without a tree and go no further.
- **A new date of the packages can add laptops**, with their firmware: the difference of the lists shows it.

## What would change it
- A command line for each device tree in systemd-stub, or clocks that Linux leaves on by itself: the options leave the other machines.

# 0100: On a machine started by U-Boot, the system saves the EFI variables

Status: accepted (2026-12-27). Completes [0028](0028-updates-and-installation-by-systemd.md) (the factory reset) for the machines of [0050](0050-an-image-for-64-bit-arm.md) that U-Boot starts. Not tried on a machine.

## Context
systemd keeps the request of a factory reset in an EFI variable, which the next start reads, and removes it once the console is erased. A PC's firmware writes its variables itself. U-Boot keeps them in a file of the boot partition, `ubootefi.var`, and no longer writes it once Linux runs: the request was refused, Settings said that the reset had failed, and nothing was erased.

An error here can erase a console twice: a request that stays in the file after the reset erases what the player did since, at any later start.

## Decision
**U-Boot accepts variables in memory, and the system writes the file.** `CONFIG_EFI_RT_VOLATILE_STORE` makes U-Boot give Linux the content of the file as a variable, `VarToFile`. Every U-Boot of Hearth takes the option from one place, `image/arm64/u-boot`. On the system's side there are only units of systemd, in the ARM image:

- **`hearth-save-variables.service` writes the file**, under another name first, then in its place. U-Boot checks its sum: after a power cut it reads the old file, the new one or none, and none holds no request. Where the firmware keeps its variables itself, the unit only needs the boot partition to be there.
- **The request is saved before the restart**, as part of the unit that Settings starts. If it cannot be saved, it is withdrawn from memory and from the file, and the player is told that the reset failed. If that fails too once the file was replaced, nothing tells what the card holds, and the console restarts at once: if it is to be erased, it is then, and not at a start weeks later.
- **The end of the reset is saved before the session starts.** A power cut before that erases the console again, while it holds nothing yet. If it cannot be saved, or if the request is still there, the session does not start and the sentence of [0015](0015-text-is-a-client-surface.md) shows: no player goes on with a console that its next start would erase. A version on trial restarts instead, until its attempts run out.

**U-Boot reads the variables of the disk it starts**, by a patch. It takes them from the first boot partition it finds otherwise, and a USB drive that holds one comes first, even if nothing on it can start. The request on the console's disk was then ignored, and stayed there until a start without that drive. If a drive is tried first and fails, U-Boot reads the variables again from the next disk.

## What was tried
In a VM without KVM, with the image of the H700, U-Boot built for the VM, and these units added to it:

| Case | What happened |
|---|---|
| A reset, then a restart | Erased once; what was written after it is kept |
| Power cut after the request, before it is saved | Not erased |
| Power cut while the partition is erased | Erased by the next start, then kept |
| Power cut once erased, before that is saved | Erased again, then kept |
| Power cut once that is saved | Not erased again |
| Boot partition that cannot be written | The request fails and is withdrawn, without a restart; the next start erases nothing |
| A second reset in the boot that follows the first, saved, then an error | Withdrawn; the next start erases nothing |
| End of the reset that cannot be saved | The session does not start, the sentence shows |
| USB drive with an empty boot partition, U-Boot without the patch | The reset is ignored, and the request stays on the console's disk |
| The same with the patch, also with a damaged boot loader on the drive | Erased once |
| The file replaced, then an error, twice | The console restarts at once |
| Request saved, then an error, and it cannot be withdrawn | The console restarts and is erased at once |

The scenario `reset-power-cut` repeats the fourth case on the whole image, with the damaged USB drive, from Settings to the data of the next player.

## Alternatives rejected
- **The request in a file of our own**, read in the initrd: a second mechanism beside systemd's, for the same thing.
- **The end of the reset saved in the initrd**: a few seconds less during which a power cut erases an empty console again, for a boot partition mounted there and nowhere else.
- **The file saved at each start or at each change**: nothing else of Hearth needs a variable to last, and each write wears a card.
- **U-Boot's variables outside the disk**, in a memory of their own: most of these machines have none.

## Consequences
- **A request stays with its disk.** Another disk started before it, such as an installation medium, neither sees it nor obeys it.
- **What else changes a variable while Linux runs is lost** at the restart, unless a reset saves it.
- **The boot loader of an installed console does not change with an update** (0050). One without the option keeps the behaviour of before: the reset fails and says so.
- **The patch is to be sent to U-Boot**, and goes once a release has it.

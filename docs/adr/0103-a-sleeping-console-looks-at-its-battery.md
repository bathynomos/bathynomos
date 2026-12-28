# 0103: A sleeping console wakes to look at its battery

Status: accepted (2026-12-28). Not tried on a machine.

## Context
A console left asleep without its charger went on until its battery was empty: the machine stopped without a power off, and lost the paused game with what it had not saved. Nothing runs during sleep, so nothing could see the charge fall. No code of BathynomOS runs as root ([0008](0008-system-integration-without-in-house-root-daemon.md)).

## Decision
**The clock of the machine wakes the console**, by a timer of the kernel that counts during sleep and ends it (`CLOCK_BOOTTIME_ALARM`). The shell holds it. That takes one capability, `CAP_WAKE_ALARM`, which systemd gives to the service manager of every ordinary user for this purpose, and which the shell's unit asks for. Where the timer is refused, the console sleeps as before and the journal says so. A machine whose clock cannot wake it does not say so: it sleeps as before too, unnoticed.

**The time to the next look follows the charge:** 3 minutes for each percent left. The looks are rare on a full battery and come close together near its end. A full battery that loses 1 % an hour is looked at about 75 times before it is empty, a few seconds each.

**UPower decides, as when the console is awake.** It holds the only levels, and powers off through logind. The shell only stays awake, in the dark, when UPower says that the battery is empty. The console does not power off after a number of days: with charge left, nothing is lost by sleeping on.

It costs one timer of the kernel, no memory worth counting, nothing in the image, and no wake-up during a game: the alarm is set only for a sleep. Only when a player ends a look can it ring once later on, for nothing.

The steps are in [lifecycle.md](../design/lifecycle.md#battery-during-sleep).

## What was tried
The kernel's simulated battery has a charge that a test can set. The scenario `empty-battery` plays a game, drains the battery until the console sleeps by itself, empties it during the sleep, and finds the save after the power off.

The machine of that scenario sleeps to RAM and its own clock wakes it, unlike in the light sleep (`s2idle`), which QEMU's clock does not end. QEMU resets the devices that share the harness's files as it wakes, and Linux has no code to start them again: they are told to keep their state.

The first runs showed two things that a test double had hidden: UPower refuses to read a battery on demand outside its debug mode, so the shell gives it a second to do so by itself after a wake; and logind repeats the state of the lid at each wake, so only a lid that was closed counts as one that opens.

## Alternatives rejected
- **systemd's suspend-then-hibernate**, which looks at the battery in the same way: it ends in a hibernation, which needs a space on the disk as large as the memory, and where that is missing it only sleeps.
- **The battery's own alarm** (ACPI `_BTP`), which wakes the machine at a level: writing it needs root, and many machines lack it.
- **A program in systemd's sleep hooks, or a unit with its own timer:** code of ours that runs as root.
- **Power off after some days asleep:** the player loses the paused game while the battery is half full.

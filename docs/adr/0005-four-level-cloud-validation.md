# 0005: Four-level cloud validation

Status: accepted (2026-12-21), amended (2026-12-21, 2026-12-22, 2026-12-23, 2026-12-27), also by [0033](0033-main-is-the-unstable-line.md) and [0050](0050-an-image-for-64-bit-arm.md) (level 3 on ARM), detailed by [0061](0061-a-drive-that-tests-a-machine.md) (level 4)

## Context
In the earlier project every check depended on a machine and a person. The first session on the Deck found five defects that green tests had missed, often because they did not run the assembled product (post-mortem of the previous prototype: `research/m5/DECK-TEST-POSTMORTEM.md` in the bathynomos-old repository, which is not public).

## Decision
1. Logic (unit, property), everywhere.
2. Assembled product: real binaries without a VM, Mesa software rendering, replayed input, screenshots and audio compared. Amended below.
3. Real image under QEMU in CI: uhid, one or two simulated screens, install, update, rollback; evidence as artifacts.
4. Real hardware: a self-test USB drive, used exceptionally, results in [`docs/hardware-log.md`](../hardware-log.md).

## Consequences
- Agent containers have no KVM, uinput or uhid: they run levels 1 and 2; level 3 runs in CI.
- Unverified at first: hardware virtualization on hosted runners; uhid replay of controllers.
- The cloud cannot prove absolute performance, real driver defects, real suspend, sound quality or Bluetooth.

## What would change it
A CI without usable virtualization (fall back to slower QEMU emulation); a real machine becoming available.

## Amended (2026-12-21)
The rule is unchanged: the judge is the assembled product. What each level runs changes with the in-house compositor ([0006](0006-in-house-smithay-compositor.md)).

1. Logic: adds fuzzing of the package reader (hostile input) and UI state driven by a virtual clock.
2. Assembled product: the compositor's headless engine replaces labwc. It provides virtual outputs of any size and orientation, hot-plug and unplug, and exact capture of every frame, inside an agent container. Dual screen is therefore tested without QEMU. The UI is captured with Mesa's software OpenGL (llvmpipe), pinned by the image snapshot (pixel stability across runs unverified; corrected 2026-12-23: the edges of text can differ by a few levels out of 255, between two runs of the same image and within one), because Qt Quick's software backend draws no shader effects ([0010](0010-ui-toolkit-by-prototype.md)).
3. Image in a VM: adds hardware twins and injected faults.
   - A twin is test data, one TOML file per machine under `tests/twins/`, reproducing what the software sees of the machine from public sources: QEMU presents its DMI strings, so hwdb rules and InputPlumber profiles match as on the real machine; an external controller is a USB gadget on a virtual host controller of the guest (`usbip-vudc` and `vhci-hcd`), which presents the descriptors of a wired Xbox 360 controller so the kernel driver and InputPlumber attach to it, and recorded reports are replayed; the panel has its native size and orientation, in the VM and in the headless engine. (Corrected 2026-12-22: twins were planned as directories, and controllers as uhid devices.)
   - Injected faults: kill the shell during a game (the game continues); kill the game host (back to home with a message); kill the compositor (recovers within seconds); power off the VM at random instants during an update (it always boots again); remove the USB drive during an import.
   - Pictures (2026-12-22): they are part of the verdict, not evidence alone. An output that must be lit shows more than one colour, one that must be off is off, the test game is upright, and the game, quick access and home are different screens. In the `games` scenario the shell is masked, so every output must show the compositor's background alone. Exact comparison stays in level 2.
4. Real hardware: unchanged; results go in the hardware log, for any machine.

The harness acts from outside, by signals and systemd. Product binaries carry no test hooks.

Still unproven in the cloud: absolute performance, real GPU drivers, hardware suspend, speakers, Bluetooth. Software OpenGL without `/dev/dri` serves the headless engine and the shell; the Steam Deck's own controller is not emulated.

## Amended (2026-12-22)
Level 3 had grown to 22 scenarios in a row, 38 to 65 minutes on every PR. It becomes a pipeline of stages, as [continuous integration practice](https://martinfowler.com/articles/continuousIntegration.html) recommends: fast checks on every push, scenarios that a merge waits for, with ten minutes as the target, and longer ones after it.

GitHub's merge queue would run the second stage on the exact result of the merge, but a repository owned by a user cannot have one. Draft PRs, which GitHub does not merge, and a required check do the same but for changes merged in between, which the run on main covers.

- **On every push:** levels 1 and 2 without the shell captures.
- **Before the merge,** once a PR is no longer a draft, on its last commit: the shell captures, two displays at once, a hung compositor, USB drives and time zone, a shell killed during play, InputPlumber killed during play, fifty trips between the game and home, installation, update.
- **After the merge, on main:** ten minutes of play on one display and on two, a game played until its size fits the machine, power cuts during updates, rollback, factory reset, crashes, failed boots, a damaged system, the controller recording, the game unit checks that level 2 also runs.
- **Dropped:** the plain boots of the Steam Deck and of the 1080p TV, which other scenarios on the same twins decide as their first step, and that of a 720p TV, which only differed by a smaller 16:9 mode.

A regression that only the stage on main sees can reach main, but not a published image: publishing needs every scenario. Which PRs wait for the image, and what comes of a tested one, is decided in [0033](0033-main-is-the-unstable-line.md).

The scenarios that a merge waits for run in the job that built the image (in [a job of their own since 2026-12-27](0033-main-is-the-unstable-line.md#amended-2026-12-27-sixty-runners)). Three parallel jobs were a few minutes faster when runners were free, and could be run again without building the image, but they queued again after the build, and the free plan's 20 concurrent jobs are often all taken.

## Amended (2026-12-23)
Levels 1 and 2 also run on GitHub's 64-bit ARM runners, free for public repositories: BathynomOS, its shell and its cores are compiled and tested there, natively, so that the code is still portable when the ARM image is built. When they run is decided in [0033](0033-main-is-the-unstable-line.md), and no merge waits for them. Level 3 does not: these runners have no `/dev/kvm`, and there is no ARM image to start.

## Amended (2026-12-23): a budget
BathynomOS must keep to small machines, and nothing measured what it takes. Each scenario of level 3 that ends with a power off now records, from the guest's journal, the highest memory use of the compositor, the shell and the game, and the time from the kernel's start to the first screen. It fails over a limit (`xtask/src/vm/budget.rs`): 384, 576 and 128 MiB, where the highest figures of the day were 320, 492 and 94, and 40 seconds, where the slowest start took 26. Ten minutes on two screens, a game on two discs and a Windows game have higher ones: the shell took up to 645 MiB with two screens, for a reason still to be found, and the Windows game 743, or 1,041 in the scenario without a shell, with Proton and the files it copies before the first start. The shell has 1,024 MiB in the scenario of the Windows game since the player answers there a game that asks before it installs (ADR 0056): the keyboard over the program is a second window, on an output of four times the pixels. The import scenario runs with 1 GB of memory.

The figures are those of the last boot. A program that a scenario restarts may lack the report of a run, which other scenarios make up for.

These figures only compare one build with another: the VM draws with its processor, and level 4 measures real machines. A limit is raised in the PR that needs it, which says what the player gets for it.

## Amended (2026-12-27): hours of play
The beta asks for 72 hours without a crash and without growth after the first hour. The scenario `endurance` does what a player does, over and over: it opens an app, starts and leaves games of several systems, sleeps during a game and at home, removes the app and installs it again from a drive, and leaves the console alone until the screen turns off. After each round, back at home, it measures from outside the memory, open files, threads, processes and writes of each service, the memory of the kernel, the data on the disk, what was written, the processor time, and how long the answers took. Any failed or restarted unit and any crash fail it.

**How 72 hours are reached.** A job on a hosted runner stops after six. The workflow `endurance`, started by hand and at most once a week, plays runs of five hours one after the other, 15 for the whole: each goes on from the disk of the one before, on the same image. What lasts on the disk (library, saves, records, logs) ages for 72 hours, across restarts as at a player's. A series that something other than the console stopped goes on, with the input `after`, from the disk of its last run that passed, on the same image. A virtual machine on a hosted runner can stand still for seconds, which a watchdog takes for a program that hangs: a run that reaches its summary reports when its host did. Only a stop that covers the time in which the program should have answered clears the console; any other failure is the console's, and starts the series again on the image that repairs it.

**What counts as growth.** A limit on the last figure would be a guess, and would miss a slow leak. A figure fails if its growth is both established and too large.

- Established over the runs, from five: their slopes agree by Student's test, with one chance in 20,000 for noise, and each third of the runs grows on average. Each run starts the console anew, so chance in one says nothing of the others. The slope judged is the smaller of that of the runs and that of their second half, since every start opens the same files and fills the same caches at about the same time.
- Established from one run to the next, from ten: the medians of the runs grow by the Mann-Kendall test, with the same certainty, and in each third of the runs.
- Established within the last run, by the same test on its samples, while there are fewer than five. The test takes samples for independent, which memory is not: hence the thirds, without which a file opened once for good would fail a run, and a wider limit for memory.
- Too large: the slope, carried on for 72 hours, passes what the figure may take. For memory, 32 MiB, a tenth of what a small game leaves on a machine with 1 GB ([0098](0098-memory-for-the-game-first.md)), and all of it, 320 MiB, for one run alone. For the disk, what is left of it in a year. For the time and the writes of a round, as much again. For files, threads and processes, nothing.

How small a leak shows depends on how much a figure moves by itself. In the first run of five hours, the shell moved within 28 MiB, by whole pictures that the drawing without a graphics processor keeps or gives back, and every other program by about 1 MiB. Simulated with the shell's figures, 15 runs fail for a leak of 200 MiB in 72 hours about eight times in ten, for one of 100 MiB once in three, and one run alone needs 800 MiB. For a program that moves by 6 MiB, 15 runs fail for 64 MiB nine times in ten.

**What this does not prove:**

- 72 hours without a restart: memory, the kernel's counters and what a program keeps start again every five hours. The slopes cover a leak that is steady, not a failure that comes suddenly after a day. Only a machine that is ours for three days would show it. Freezing the whole VM between two jobs would too, but QEMU cannot move the shared folders and the sound device of the harness, nor promise that the next runner has the same processor;
- one game played for hours: each is played for half a minute, and what it or the compositor frees when it closes is not seen. The scenario `play` measures ten minutes of one;
- the sleep of a real machine: the kernel stops at the stage where every program is frozen, since the virtual graphics card loses its pictures in a real one. The scenario `empty-battery` sleeps for real, once and with its screens off ([0103](0103-a-sleeping-console-looks-at-its-battery.md));
- a download from the network: the installation reads a drive;
- drivers, temperature and battery, which belong to level 4.

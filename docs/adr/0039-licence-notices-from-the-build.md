# 0039: The build writes the licence notices of the image

Status: accepted (2026-12-22), amends [0022](0022-libretro-cores.md)

## Context
Most licences of the code in the image ask that their text, or at least their copyright line, comes with the binaries. The image had those of the cores' `license_files`, InputPlumber, the fonts, the icons and the game catalogs. It lacked those of the Rust crates linked into BathynomOS's programs and into InputPlumber, of Rust's standard library, of the shaders compiled into `bathynomos-emu`, and of the code from other projects inside the cores, whose notices are only in comments of the sources. The texts of the common licences (GPL, LGPL, Apache), which Arch's packages name without including them, were missing too: they are in the package `licenses`, which nothing pulled in.

A list kept by hand is wrong at the first dependency bump that forgets it.

## Decision
The build derives the notices from what it builds, and fails when it cannot tell what a program contains or when a crate has no licence text. Everything goes under `/usr/share/licenses/`, which About reads ([content.md](../design/content.md#about)).

- **Crates.** `cargo xtask licenses` asks Cargo which crates each program links, with the lock file and the features of the build, and installs every licence and notice file of each crate under `crates/<name>-<version>/`. It covers BathynomOS's programs, which must be exactly those the image has, and InputPlumber's. A crate published without its text is listed in `image/licenses/crates.toml` or `image/inputplumber/licenses/crates.toml`, with a copy of the text and where it comes from. The command fails for a crate with neither, for an entry that is no longer needed, and for a licence that the rule of 0022 refuses. A crate may also rely on Unicode-3.0.
- **Cores.** The compiler writes beside each object a dependency file, which names the sources and headers it comes from: a recipe asks for it with `-MMD` where the core's build does not. The build collects the comments of those files that speak of copyright or of a licence into `<core>/NOTICES`, each once, under the names of the files that carry it. It fails for an object without a dependency file.
- **BathynomOS.** The files of BathynomOS's crates with a licence tag of their own, the shaders above all, go through the same collection into `bathynomos/NOTICES`, and the texts of `LICENSES/` are installed beside it. A project whose sources a crate holds whole, as `bathynomos-rcheevos` does, has its licence and its notices in a directory of its own.
- **Boot loaders.** U-Boot and Trusted Firmware-A go through the same collection, from the files in which their builds record what each object is made from. A loader that is on a card and in no package ([0069](0069-a-family-with-a-kernel-of-its-own.md)) has its notices in the image that the card starts, and beside the loader where it is built.
- **Rust's standard library.** The toolchain's own notice file, `COPYRIGHT-library.html`, in `rust/`.
- **Proton.** `image/proton/licenses.sh` takes the texts from the sources of its components, and from those of Wine's Mono and Gecko, which its package holds already built, without their texts.
- **Packages of the distribution.** Each installs its own texts, and the package `licenses` the common ones. The image has no documentation, but it keeps the texts there that a link in `/usr/share/licenses/` leads to (`image/mkosi.sandbox`): the build fails when one is missing.

Once everything is installed, and before mkosi forgets the packages, `cargo xtask licenses list` writes `/usr/share/bathynomos/components.json`: every component by name, with its licences as SPDX expressions and its texts. The packages come from pacman's database, the crates from what the two commands above installed, the licences of the cores from their recipes, and the rest from `image/licenses/components.toml`. A package that names a common licence gets its text from the package `licenses`. The command fails for a component without any text, for a file of `/usr/share/licenses/` that belongs to none, and for a core missing from `components.toml`, so nothing is added without being listed. Pages in HTML become text, which is all that the shell shows.

A component without a licence that lets BathynomOS distribute it is left out of the build: the target `deck` of InputPlumber, for the crate virtual-usb, and a font of BlastEm (0022), by a patch; and `lsteamclient` of Proton, built from Valve's Steamworks SDK. The archive of the sources of Proton leaves it out too ([0074](0074-the-sources-of-what-the-images-contain.md)). That library only joins a game to a Steam client that runs beside it, and Wine does without it when it is missing.

## Alternatives rejected
- **cargo-about.** It picks one licence text per crate, so it leaves out the third-party notices some crates carry beside it, and it writes a text with a blank copyright line for a crate published without one instead of failing.
- **The licence files of the cores' sources alone.** Mesen has one file, the GPL, for the code of about ten projects.
- **Every notice of a core's source tree.** The trees hold code that is not built, some of it under licences the rule refuses: the notices would describe another program.

## Consequences
- CI checks the crates of BathynomOS on every change of the code; those of InputPlumber and the notices of the cores are checked where they are built.
- A crate's licence file is not read: one crate of InputPlumber, serialport, has only a pointer to the MPL-2.0, whose text comes with the package `licenses`.
- A file compiled into a core without any notice is not detected: `unverified` in the recipes stays a record kept by hand.
- Whether each package of the distribution is complete is left to the distribution: one with a text but without that of its second licence is accepted.
- The list has the packages of the system, not those of the initrd. `image/mkosi.initrd.conf` removes the four that only the initrd had, with what they bring; nothing checks that a new version of mkosi adds no other.
- What the distribution names in its own words, such as `custom:BSD-like`, is no SPDX identifier: it becomes a `LicenseRef-`, which About shows as the component's own licence.
- The licences in `components.toml` are read from the sources and written by hand. A new version can change them without the build noticing.

## What would change this
- virtual-usb gets a licence compatible with the GPL-3.0: the patch of InputPlumber is dropped.

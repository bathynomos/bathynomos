# 0120: The app for a computer is one file for each system, which needs nothing else installed

Status: accepted, built for Windows, Linux and macOS. Completes [0091](0091-the-preparation-tool.md) and [0119](0119-the-window-of-the-app.md).

## Context
A player downloads the app on a computer where neither Qt nor anything of BathynomOS is. They may have no right to install programs, and never open a terminal. The Steam Deck, in desktop mode, has a system that its owner cannot add packages to.

The app holds more than its program: the one that reads discs, which runs with no rights ([0091](0091-the-preparation-tool.md)), the titles of games ([0018](0018-game-library.md)), Qt, and the notices that all of them ask for ([0039](0039-licence-notices-from-the-build.md)).

## Decision
- **Windows: an installer** for the player alone, in `%LOCALAPPDATA%\Programs`, which asks for no rights and no question: it puts the app in the Start menu and opens it. A newer one takes the place of the version that is there, once it is unpacked whole, and closes the app if the player agrees. What the player set is in another folder, which neither a new version nor the uninstaller touches. NSIS makes it on the machine that adds the titles and the licences. Qt's own `windeployqt` chooses the parts of Qt. The runtime of the compiler is beside the program, as Microsoft allows, so nothing else is installed.
- **Linux: one AppImage**, which starts on a double click. It is the folder of the app in a squashfs image, behind the published runtime of AppImage, pinned by its digest. `tools/app/linux.py` chooses the parts of Qt from what the pages import, and adds the libraries of X11 that desktops do not all install. The others come from the system, with a C library of version 2.39 or later: SteamOS, Ubuntu 24.04, Fedora 40, Debian 13. The dialogs of files are those of the desktop, by its portal.
- **macOS: a disk image**, whose app the player drags to the applications. It holds the programs for both kinds of processors. Qt's own `macdeployqt` chooses the parts of Qt, which asks for macOS 14.4 or later. Its signature names nobody: a Mac with an Apple processor starts nothing without one.
- **The notices come from the build**: `cargo xtask licenses app` takes those of the crates for the target, and the texts of the licences that Qt's own lists (SPDX) name. Those of the icons, of ICU, of the libraries of X11 and of the runtime of AppImage are added to them, and `SOURCES.txt` says where the sources of all this are. Certificates are those of the system: the app brings no list of authorities.
- **The icon of the app is the ball of the logo**, on a tile.
- **The workflow `App` makes the files**, then opens them on a machine without Qt: each must show its window and say nothing wrong.

## Consequences
- A file that is not signed gets a warning: of SmartScreen on Windows, which the player passes with "More info". How it is signed stays open, as in 0091.
- The app does not update itself: a new version is downloaded in its place. What the player set is in the folder of their account, and stays.
- macOS does not open a downloaded app that Apple has not checked, until the player allows it in the settings of their Mac, under "Privacy & Security". Only an account of a developer at Apple removes that.
- **On macOS the reader of discs is confined by `sandbox_init`**, with the profile of a program that only computes. Apple calls it deprecated, and gives nothing else to a program that gives up its rights by itself: browsers use it too.
- An AppImage is not in the menus of the desktop until the player puts it there.

## Alternatives rejected
- **A `.zip` on Windows**: the player has to extract it, choose where it stays, find its program among the parts of Qt, and replace the folder for each new version.
- **An MSIX package**: Windows opens none that is not signed.
- **Inno Setup**: it runs on Windows alone, where the licences are not made.
- **Flatpak**: the right place for a Linux app is a store, which the project is not in yet; a single `.flatpak` file asks for its runtime from one. Its sandbox also stands in the way of plugins, which are programs of the player.
- **linuxdeploy**: a second tool that guesses what the app uses, where Qt's own list of imports says it.
- **Qt linked in the program**: the LGPL then asks for the objects of every version, and the styles of Qt are made to be loaded.

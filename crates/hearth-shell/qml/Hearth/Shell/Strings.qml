pragma Singleton

import QtQuick
import Hearth.Design
import Hearth.Shell

// Interface strings built from state values.
QtObject {
    id: root

    // In percent; empty while there is nothing to adjust.
    function level(percent, muted) {
        if (percent < 0)
            return "";
        return muted ? root.muted : String(percent);
    }

    //: In place of the volume while the sound is off.
    readonly property string muted: qsTr("Muted")
    readonly property string cancel: qsTr("Cancel")
    //: Closes the on-screen keyboard, over a program.
    readonly property string close: qsTr("Close")
    //: The name of a player who chose none: %1 is a number, from 1.
    readonly property string defaultName: qsTr("Profile %1")
    //: The panel, and the button that opens it, for the order and the filters of the library.
    readonly property string beyondConsole: qsTr("This console can't run this game")
    //: The games of all the consoles of the player, that this one does not have.
    readonly property string allMyGames: qsTr("All my games")
    readonly property string gameDetails: qsTr("Game details")
    //: The page of a game with the saves that others took the place of.
    readonly property string earlierSaves: qsTr("Earlier saves")
    //: What A does with a game: opens the list of the consoles and of the home servers that can receive it. The title of that page too.
    readonly property string sendToDevice: qsTr("Send to a device")
    readonly property string noneMatches: qsTr("No games match these filters.")
    readonly property string sortAndFilter: qsTr("Sort and filter")
    //: The apps that the makers of the console make for it.
    readonly property string hearthApps: qsTr("Hearth apps")
    //: The version of an app that a USB drive or a download brings is no longer the one offered.
    readonly property string newerNeeded: qsTr("A newer version is needed")
    //: The makers of the console took back an app that a USB drive or a download brings.
    readonly property string withdrawn: qsTr("No longer offered")
    //: A file or a catalogue is made for a later version of the system of the console.
    readonly property string needsNewerHearth: qsTr("Needs a newer Hearth")
    readonly property string notDownloaded: qsTr("Couldn't be downloaded")
    readonly property string enterName: qsTr("Enter a name")
    //: Beside the button that types: held on a letter, it shows its accented forms.
    readonly property string holdForAccents: qsTr("Hold for accents")

    //: Closes the questions that a game asks before it installs, which gives up installing it.
    readonly property string stopInstalling: qsTr("Stop installing")

    //: What a button does: opens the page on which the player signs in to a store.
    readonly property string signIn: qsTr("Sign in")

    function signingIn(store) {
        //: %1 is the name of a store, such as "GOG".
        return qsTr("Signing in to %1").arg(store);
    }

    function gameCount(count) {
        return qsTr("%Ln games", "", count);
    }

    function gamesShown(count) {
        return qsTr("%Ln games shown", "", count);
    }

    // How many of the games of a tab the filters leave.
    function filteredCount(shown, total) {
        //: %L1 is how many games the filters leave, of all those there are.
        return qsTr("%L1 of %Ln games", "", total).arg(shown);
    }

    function titleCount(games, apps) {
        if (apps === 0)
            return gameCount(games);
        if (games === 0)
            return qsTr("%Ln apps", "", apps);
        //: %Ln counts the games and the apps on the console together.
        return qsTr("%Ln games and apps", "", games + apps);
    }

    // The name the player chose for a profile, or the one it has by default.
    function profileName(profile) {
        return profile.number > 0 ? defaultName.arg(profile.number) : profile.name;
    }

    // The day and the time of `unixMs`: "Today, 20:15".
    function moment(unixMs) {
        //: %1 is a day, such as "Today" or "18 July 2026", and %2 a time, such as "20:15".
        return qsTr("%1, %2").arg(WallClock.day(unixMs, WallClock.today)).arg(WallClock.timeOf(unixMs));
    }

    // Where and when a game of another console was played last, `unixMs`.
    function startedOn(console, unixMs) {
        const hours = Math.floor((Date.now() - unixMs) / 3600000);
        if (hours < 1)
            //: %1 is the name of the console where a game was played last.
            return qsTr("Started on %1, less than an hour ago").arg(console);
        if (hours < 24)
            //: %1 is the name of the console where a game was played last.
            return qsTr("Started on %1, %Ln hours ago", "", hours).arg(console);
        const days = Math.floor(hours / 24);
        if (days < 31)
            //: %1 is the name of the console where a game was played last.
            return qsTr("Started on %1, %Ln days ago", "", days).arg(console);
        //: %1 is the name of the console where a game was played last, and %2 a day, such as "18 July 2026".
        return qsTr("Started on %1, %2").arg(console).arg(WallClock.day(unixMs, WallClock.today));
    }

    // The name of a device that does not answer, a `holder` of `ShellController.elsewhereGame`.
    function off(holder) {
        if (holder.server)
            //: %1 is the name of a home server.
            return qsTr("%1, which is off", "server").arg(holder.name);
        //: %1 is the name of a console.
        return qsTr("%1, which is off", "console").arg(holder.name);
    }

    // Which device has a game, and whether it answers.
    function holder(holder) {
        //: Where a game is: %1 is the name of a console, or "Bedroom, which is off".
        return qsTr("On %1").arg(holder.on ? holder.name : off(holder));
    }

    // Why a game of another device does not run here; empty for one that does.
    function cannotRunElsewhere(game) {
        switch (game.standing) {
        case Shell.GameCannotRun:
            return beyondConsole;
        case Shell.GameTooRecent:
            return needsNewerHearth;
        default:
            return "";
        }
    }

    // What A does on a game of another device.
    function getElsewhere(game) {
        if (cannotRunElsewhere(game) !== "")
            return qsTr("Details");
        const comes = game.standing !== Shell.GameComing;
        //: What a button does on a game that has several versions: shows them.
        return comes && game.versions.length > 1 ? qsTr("Choose a version") : getVersion(game.standing);
    }

    function getVersion(standing) {
        switch (standing) {
        case Shell.GameOnDeviceOff:
            //: What a button does on a game of a console that is off: the game comes once it is on.
            return qsTr("Ask for it");
        case Shell.GameComing:
            //: What a button does, on a game being downloaded: shows how far the download of the focused game is.
            return qsTr("Show");
        default:
            return qsTr("Download");
        }
    }

    // Hours and minutes: "12 h 40 min", "1 h 02 min", "47 min".
    function duration(seconds) {
        const hours = Math.floor(seconds / 3600);
        const minutes = Math.floor(seconds / 60) % 60;
        if (hours === 0) {
            //: A length of time under an hour, in minutes: "47 min".
            return qsTr("%1 min").arg(minutes);
        }
        //: A length of play: %1 hours and %2 minutes, always two digits, "12 h 05 min".
        return qsTr("%L1 h %2 min").arg(hours).arg(String(minutes).padStart(2, "0"));
    }

    // The console or the store that a save comes from.
    function saveHolder(save) {
        //: The console that a save was made on, or that holds it, when it is this one.
        return save.holder === "" ? qsTr("This console") : save.holder;
    }

    // What tells a save from the others of its game: when it was written and how long the game
    // had been played.
    function saveFacts(save) {
        //: In place of when a save was written.
        const written = save.written === undefined ? qsTr("Date unknown") : moment(save.written);
        return save.played === undefined ? written : `${written} · ${duration(save.played)}`;
    }

    // "1.4 GB", "384 KB": decimal units, one decimal under 100 unless it is
    // zero.
    function size(bytes) {
        const units = [
            //: A size in kilobytes, of 1000 bytes: "384 KB".
            qsTr("%1 KB"),
            //: A size in megabytes: "36 MB".
            qsTr("%1 MB"),
            //: A size in gigabytes: "1.4 GB".
            qsTr("%1 GB"),
            //: A size in terabytes: "1.8 TB".
            qsTr("%1 TB")
        ];
        let unit = 0;
        let value = Math.max(0.1, bytes / 1000);
        while (value >= 999.5 && unit < units.length - 1) {
            value /= 1000;
            unit += 1;
        }
        const decimals = value < 99.95 && Math.round(value * 10) % 10 !== 0 ? 1 : 0;
        return units[unit].arg(value.toLocaleString(Qt.locale(), "f", decimals));
    }

    // 100 only once all is done.
    function wholePercent(done, total) {
        return total > 0 ? Math.floor(100 * done / total) : 0;
    }

    // How much of a transfer is done.
    function share(done, total) {
        return percent(wholePercent(done, total));
    }

    // How many games and apps a drive brings from recipes.
    function toInstall(count) {
        //: Games and apps on a USB drive that the console can install.
        return qsTr("%Ln to install", "", count);
    }

    // How many catalogues a drive gives the address of.
    function toAdd(count) {
        return qsTr("%Ln catalogues to add", "", count);
    }

    // Where an import comes from.
    function drive(label) {
        //: Where a transfer comes from: %1 is the name of the USB drive.
        return label !== "" ? qsTr("USB drive “%1”").arg(label) : qsTr("USB drive");
    }

    // Whether a transfer goes on only once the player does something.
    function transferNeedsPlayer(state) {
        return state >= Shell.TransferNeedsFiles;
    }

    // What becomes of a transfer, as `ShellController.transfers` has it.
    function transferState(transfer) {
        switch (transfer.state) {
        case Shell.TransferWaiting:
            //: A download that waits for the one before it.
            return qsTr("Waiting");
        case Shell.TransferWaitingForNetwork:
            return qsTr("Waiting for the network");
        case Shell.TransferWaitingForDevice:
            //: %1 is the name of the console that has the game, which is off.
            return qsTr("Waiting for %1").arg(transfer.origin);
        case Shell.TransferGone:
            return qsTr("No console has it any more");
        case Shell.TransferPaused:
            //: A download that the player paused; %1 is the percentage done.
            return qsTr("Paused · %1").arg(share(transfer.copied, transfer.total));
        case Shell.TransferInstalling:
            return qsTr("Installing");
        case Shell.TransferNeedsFiles:
            //: Another set of files than those that the player chose is needed to go on.
            return qsTr("Needs other files");
        case Shell.TransferNeedsDrive:
            return qsTr("Needs the drive it was asked from");
        case Shell.TransferNeedsGamesDrive:
            //: The drive that keeps games, where a transfer goes.
            return qsTr("Needs the drive where it goes");
        case Shell.TransferNeedsSignIn:
            //: The player is to sign in to the store that a game comes from.
            return qsTr("Needs you to sign in");
        case Shell.TransferDamaged:
            return qsTr("Damaged file");
        case Shell.TransferTooLarge:
            return qsTr("Not enough space");
        case Shell.TransferTooRecent:
            return needsNewerHearth;
        case Shell.TransferDriveUnreadable:
            return qsTr("The drive can't be read");
        case Shell.TransferNotDownloaded:
            return notDownloaded;
        case Shell.TransferOutdated:
            return newerNeeded;
        case Shell.TransferWithdrawn:
            return withdrawn;
        case Shell.TransferRefused:
            //: About a game that the player asked a store for.
            return qsTr("The store doesn't give this game");
        case Shell.TransferNotPrepared:
            return qsTr("Couldn't be prepared");
        case Shell.TransferOpening:
            //: The questions that a game asks before it installs are about to show.
            return qsTr("Opening");
        case Shell.TransferOpen:
            //: The questions that a game asks before it installs wait behind home.
            return qsTr("Paused");
        case Shell.TransferNeedsAnswer:
            return qsTr("This game asks questions before it installs");
        case Shell.TransferNotInstalled:
            return qsTr("Couldn't be installed");
        default:
            return share(transfer.copied, transfer.total);
        }
    }

    function timeLeft(seconds) {
        //: Time left; %1 is a length of time, such as "12 min".
        return qsTr("About %1").arg(duration(60 * Math.max(1, Math.round(seconds / 60))));
    }

    function importFailure(reason) {
        switch (reason) {
        case Shell.DamagedFile:
            return qsTr("Damaged file");
        case Shell.NeedsNewerHearth:
            return needsNewerHearth;
        case Shell.EncryptedGame:
            return qsTr("Encrypted game");
        case Shell.NotInstalled:
            return qsTr("Couldn't be installed");
        case Shell.UnreadableFile:
            return qsTr("Couldn't be read");
        case Shell.NoSpace:
            return qsTr("Not enough space");
        case Shell.NotCopied:
            return qsTr("Couldn't be copied");
        default:
            return qsTr("Not a recognised game");
        }
    }

    // The product's own name, which some regions change; empty for a program made for
    // this console, which has none.
    function platform(system) {
        switch (system) {
        case Shell.GameBoyAdvance:
            return qsTr("Game Boy Advance");
        case Shell.FirstGameBoy:
            return qsTr("Game Boy");
        case Shell.GameBoyColor:
            return qsTr("Game Boy Color");
        case Shell.Nes:
            return qsTr("NES");
        case Shell.SuperNes:
            return qsTr("Super NES");
        case Shell.MegaDrive:
            return qsTr("Mega Drive");
        case Shell.FirstPlayStation:
            return qsTr("PlayStation");
        case Shell.NintendoDs:
            return qsTr("Nintendo DS");
        case Shell.Nintendo3ds:
            return qsTr("Nintendo 3DS");
        case Shell.PlayStationPortable:
            return qsTr("PlayStation Portable");
        case Shell.Pc:
            return qsTr("PC");
        default:
            return "";
        }
    }

    // Why an update stopped; empty for one that did not.
    function updateEnd(end) {
        switch (end) {
        case Shell.UpdateDriveRemoved:
            return qsTr("The USB drive was removed. This console is unchanged.");
        case Shell.UpdateNotDownloaded:
            return qsTr("The update couldn't be downloaded. This console is unchanged.");
        case Shell.UpdateFilesDamaged:
            return qsTr("The update on this USB drive is damaged. This console is unchanged.");
        case Shell.UpdateNotWritten:
            return qsTr("The update couldn't be written. This console is unchanged.");
        default:
            return "";
        }
    }

    // Which screens are on beside an external display.
    function displayMode(mode) {
        switch (mode) {
        case Shell.ExternalScreen:
            //: The screens in use: the external display alone.
            return qsTr("External");
        case Shell.ThisScreen:
            //: The screens in use: the console's own alone.
            return qsTr("This screen");
        case Shell.BothScreens:
            //: The screens in use: the external display and the console's own.
            return qsTr("Both");
        default:
            return "";
        }
    }

    function interfaceSize(size) {
        switch (size) {
        case Shell.LargeSize:
            //: A size of the interface, above Standard.
            return qsTr("Large");
        case Shell.LargerSize:
            //: The biggest size of the interface, above Large.
            return qsTr("Larger");
        default:
            //: The usual size of the interface, below Large.
            return qsTr("Standard");
        }
    }

    // The city and the offset of the time zone in use, on the Julian day
    // `day`: "Paris (UTC+01:00)", or "UTC" alone.
    function timeZone(shell, day) {
        if (shell.timeZone === "")
            return "";
        if (shell.timeZone === "UTC")
            return zoneRegion(Shell.UtcRegion);
        const city = shell.cityOf(shell.timeZone, day);
        if (city.name === undefined)
            return "";
        //: A time zone: %1 is a city and %2 its offset, "Paris (UTC+01:00)".
        return qsTr("%1 (%2)").arg(city.name).arg(offset(city.offset));
    }

    function hourCycle(twelveHour) {
        return twelveHour ? qsTr("12-hour") : qsTr("24-hour");
    }

    // What the buttons do on the date and the time, at rest and edited.
    function clockHints(editing) {
        return editing ? [
            {
                button: HintBar.UpDown,
                label: qsTr("Adjust")
            },
            {
                button: HintBar.Back,
                label: qsTr("Cancel")
            },
            {
                button: HintBar.Accept,
                //: Keeps the date or the time as edited.
                label: qsTr("Keep")
            }
        ] : [
            {
                button: HintBar.Back,
                label: qsTr("Back")
            },
            {
                button: HintBar.Accept,
                //: Starts changing the date or the time.
                label: qsTr("Edit")
            }
        ];
    }

    // The offset of a time zone, in minutes from UTC: "UTC+01:00".
    function offset(minutes) {
        const twoDigits = number => String(number).padStart(2, "0");
        const size = Math.abs(minutes);
        return "UTC" + (minutes < 0 ? "\u2212" : "+") + twoDigits(Math.floor(size / 60)) + ":" + twoDigits(size % 60);
    }

    // Where the player looks for a time zone first.
    function zoneRegion(region) {
        switch (region) {
        case Shell.Africa:
            return qsTr("Africa");
        case Shell.America:
            return qsTr("America");
        case Shell.Antarctica:
            return qsTr("Antarctica");
        case Shell.Asia:
            return qsTr("Asia");
        case Shell.Atlantic:
            //: The islands of the Atlantic Ocean.
            return qsTr("Atlantic");
        case Shell.Australia:
            return qsTr("Australia");
        case Shell.Europe:
            return qsTr("Europe");
        case Shell.Indian:
            //: The islands of the Indian Ocean.
            return qsTr("Indian Ocean");
        case Shell.Pacific:
            //: The islands of the Pacific Ocean.
            return qsTr("Pacific");
        case Shell.UtcRegion:
            //: Coordinated Universal Time, the time zone of no place.
            return qsTr("UTC");
        default:
            return "";
        }
    }

    // Of a delay before the console acts by itself; 0 is never.
    function delay(minutes) {
        if (minutes === 0)
            return qsTr("Never");
        if (minutes < 60)
            //: A length of time under an hour, in minutes: "47 min".
            return qsTr("%1 min").arg(minutes);
        //: A length of time in hours: "2 h".
        return qsTr("%1 h").arg(minutes / 60);
    }

    function picture(picture) {
        switch (picture) {
        case Shell.SoftPicture:
            //: A look of the picture of games: smoothed.
            return qsTr("Soft");
        case Shell.OriginalPicture:
            //: A look of the picture of games: as on the screen of their time.
            return qsTr("Original screen");
        default:
            //: A look of the picture of games: every pixel crisp.
            return qsTr("Sharp");
        }
    }

    function surround(surround) {
        return surround === Shell.BlurredPicture ? qsTr("Blurred picture") : qsTr("Black bars");
    }

    readonly property string wifiBlocked: qsTr("Turned off by a switch on this device")
    readonly property string bluetoothOff: qsTr("Bluetooth is off in airplane mode")
    readonly property string bluetoothNeeded: qsTr("The controller you're using needs Bluetooth")
    readonly property string networkSetsClock: qsTr("The network sets the clock")
    readonly property string waitForDevice: qsTr("Wait for the other device")
    readonly property string airplaneMode: qsTr("Airplane mode")
    //: What a network being joined does, or a device being paired.
    readonly property string connecting: qsTr("Connecting…")
    //: What a button does to a setting that is on.
    readonly property string turnOff: qsTr("Turn off")
    //: What a button does to a setting that is off.
    readonly property string turnOn: qsTr("Turn on")

    readonly property string testButtons: qsTr("Test buttons")
    readonly property string changePlayerOrder: qsTr("Change player order")
    readonly property string pairController: qsTr("Pair a controller")
    readonly property string pairHeadphones: qsTr("Pair headphones")

    function controllerNumber(player) {
        //: %1 is the number of a player, from 1.
        return qsTr("Controller %L1").arg(player);
    }

    function percent(value) {
        //: %1 is a percentage.
        return qsTr("%L1 %").arg(value);
    }

    // What tells one of the shell's `unpairedControllers` from its like: its
    // name and its battery.
    function connectedController(controller) {
        const battery = controller.battery ?? -1;
        return [controller.name ?? "", battery >= 0 ? percent(battery) : ""].filter(part => part !== "").join(" · ");
    }

    //: Why the open game can't be removed, or its drive ejected: %1 is its
    //: title.
    readonly property string closeFirst: qsTr("Close %1 first")
    //: Why the buttons of a controller can't be tested: %1 is the title of
    //: the open game.
    readonly property string closeToTest: qsTr("Close %1 to test buttons")
    //: %1 is the title of a game.
    readonly property string gameClosing: qsTr("%1 is closing")

    // For one of the shell's `gamesDrives` or `disks`.
    function driveName(drive) {
        //: A disk that does not say its name.
        return drive?.name || qsTr("Unnamed drive");
    }

    // For one of the shell's `devices`, `headphones` or `foundDevices`.
    function deviceIcon(device) {
        switch (device.kind) {
        case Shell.KeyboardDevice:
            return "keyboard";
        case Shell.AudioDevice:
            return "headphones";
        default:
            return "game-controller";
        }
    }

    //: The page of the consoles and of the server that share games and saves with this one.
    readonly property string myDevices: qsTr("My devices")
    readonly property string addConsole: qsTr("Add a console")
    //: Makes a device the player's no more.
    readonly property string removeDevice: qsTr("Remove this device")
    //: Takes the console out of the devices of the player, which share games and saves.
    readonly property string stopSharing: qsTr("Stop sharing")

    //: The player has to say if a device stays, or who a player is.
    readonly property string waitsForAnswer: qsTr("Waiting for your answer")

    // For a device as the shell's `homeDevice` has it.
    function homeDeviceIcon(device) {
        return device.server ? "hard-drive" : "device-tablet";
    }

    // When such a device last answered.
    function seen(device) {
        if (device.seen === 0)
            //: In place of when a device was last seen: it is on and answers.
            return qsTr("Now");
        //: In place of when a device was last seen.
        return device.seen < 0 ? qsTr("Not seen yet") : moment(device.seen);
    }

    // What such a device is, when it was seen and what added it.
    function homeDeviceFacts(device) {
        const facts = [device.friend ? qsTr("A friend's console") : device.server ? qsTr("Home server") : qsTr("Console")];
        if (device.seen > 0)
            //: %1 is a day and a time, such as "Today, 20:15".
            facts.push(qsTr("Last seen: %1").arg(moment(device.seen)));
        else
            facts.push(device.seen === 0 ? qsTr("On now") : seen(device));
        if (device.addedBy !== "")
            //: %1 is the name of the console that added this one.
            facts.push(qsTr("Added by %1").arg(device.addedBy));
        return facts.join(" · ");
    }

    // What A does on a setting that is on or off.
    function switches(on) {
        return on ? turnOff : turnOn;
    }

    // `network` is the name of the network that the player joins.
    function entryTitle(subject, network) {
        switch (subject) {
        case Shell.PasswordText:
            return qsTr("Password");
        case Shell.NetworkPasswordText:
            //: %1 is the name of a Wi-Fi network.
            return qsTr("Password for %1").arg(network);
        case Shell.WrongPasswordText:
            //: %1 is the name of a Wi-Fi network.
            return qsTr("Wrong password for %1").arg(network);
        case Shell.NetworkNameText:
            return qsTr("Network name");
        case Shell.CatalogueAddressText:
            //: The title of the screen where the player types where a list of games and apps is, such as "example.org/games".
            return qsTr("Address of the catalogue");
        case Shell.ConsoleNameText:
            return qsTr("Name of this console");
        case Shell.DeviceNameText:
            return qsTr("Name of the device");
        case Shell.GameSearchText:
            //: The title of the page where the player types a part of the name of a game.
            return qsTr("Search");
        case Shell.DeviceAddressText:
            //: The title of the screen where the player types where another console is on the network.
            return qsTr("Address of the other console");
        default:
            //: The title of the screen where the player types a name.
            return qsTr("Name");
        }
    }

    // What a key of the on-screen keyboard without a label reads, empty for
    // one that shows an icon.
    function keyWord(kind, symbols) {
        switch (kind) {
        case TextEntryView.PageKey:
            //: On the key of the on-screen keyboard that shows the letters again.
            return symbols ? qsTr("abc") : "#+=";
        case TextEntryView.SpaceKey:
            //: On the space bar of the on-screen keyboard.
            return qsTr("Space");
        case TextEntryView.DoneKey:
            //: On the key of the on-screen keyboard that accepts the text.
            return qsTr("Done");
        case TextEntryView.EnterKey:
            //: On the key of the on-screen keyboard that does what Enter does in a program.
            return qsTr("Enter");
        default:
            return "";
        }
    }

    // The spoken name of a key that is not a character.
    function keyName(kind, label, shift, symbols, revealed) {
        switch (kind) {
        case TextEntryView.ArrangementKey:
            //: The spoken name of the key that changes where the letters of the on-screen keyboard stand. %1 is where they stand: "AZERTY".
            return qsTr("Keyboard layout: %1").arg(label);
        case TextEntryView.BackspaceKey:
            //: The spoken name of the key that erases the character before.
            return qsTr("Backspace");
        case TextEntryView.ShiftKey:
            if (shift === TextEntryView.ShiftLock)
                //: The spoken name of the Shift key while all letters are capitals.
                return qsTr("Shift, locked");
            if (shift === TextEntryView.ShiftOnce)
                //: The spoken name of the Shift key while the next letter is a capital.
                return qsTr("Shift, on");
            return qsTr("Shift");
        case TextEntryView.PageKey:
            //: The spoken names of the key that changes the page of the keyboard.
            return symbols ? qsTr("Letters") : qsTr("Symbols");
        case TextEntryView.LeftKey:
            //: The spoken name of the key that moves the caret in the text.
            return qsTr("Caret left");
        case TextEntryView.RightKey:
            //: The spoken name of the key that moves the caret in the text.
            return qsTr("Caret right");
        case TextEntryView.RevealKey:
            return revealed ? qsTr("Hide password") : qsTr("Show password");
        case TextEntryView.SideKey:
            //: The spoken name of the key that moves the on-screen keyboard to the other side of the screen: from the bottom to the top, and back.
            return qsTr("Move the keyboard");
        default:
            return keyWord(kind, symbols);
        }
    }

    // Why a text that is too short cannot be given back.
    function atLeast(count) {
        return qsTr("At least %Ln characters", "", count);
    }

    function confirmChoice(choice) {
        return choice === Shell.AlwaysBottom ? qsTr("Bottom button") : qsTr("Follow the controller");
    }

    function buttonLayout(layout) {
        return layout === Shell.MatchingLabels ? qsTr("Matching labels") : qsTr("Original layout");
    }

    // A button of a game's own console, as printed on it.
    function gameButton(mark) {
        switch (mark) {
        case Shell.MarkA:
            return "A";
        case Shell.MarkB:
            return "B";
        case Shell.MarkC:
            return "C";
        case Shell.MarkX:
            return "X";
        case Shell.MarkY:
            return "Y";
        case Shell.MarkZ:
            return "Z";
        case Shell.MarkL:
            return "L";
        case Shell.MarkR:
            return "R";
        case Shell.MarkL1:
            return "L1";
        case Shell.MarkR1:
            return "R1";
        case Shell.MarkL2:
            return "L2";
        case Shell.MarkR2:
            return "R2";
        case Shell.MarkL3:
            return "L3";
        case Shell.MarkR3:
            return "R3";
        case Shell.MarkMode:
            return "Mode";
        case Shell.MarkSelect:
            return "Select";
        case Shell.MarkStart:
            return "Start";
        case Shell.MarkCross:
            //: The button of a PlayStation controller marked with a cross.
            return qsTr("Cross");
        case Shell.MarkCircle:
            //: The button of a PlayStation controller marked with a circle.
            return qsTr("Circle");
        case Shell.MarkSquare:
            //: The button of a PlayStation controller marked with a square.
            return qsTr("Square");
        case Shell.MarkTriangle:
            //: The button of a PlayStation controller marked with a triangle.
            return qsTr("Triangle");
        default:
            return "";
        }
    }

    // What closing the open game or app loses; empty for an app whose data is
    // saved.
    function lostByClosing(saveError, name, app) {
        switch (saveError) {
        case Shell.StorageFull:
            if (app)
                //: %1 is the title of an app.
                return qsTr("%1 couldn't save its data because storage is full. Its latest changes will be lost.").arg(name);
            //: %1 is the title of a game.
            return qsTr("%1 couldn't save because storage is full. Progress since its last successful save will be lost.").arg(name);
        case Shell.OtherSaveError:
            if (app)
                //: %1 is the title of an app.
                return qsTr("%1 couldn't save its data. Its latest changes will be lost.").arg(name);
            //: %1 is the title of a game.
            return qsTr("%1 couldn't save. Progress since its last successful save will be lost.").arg(name);
        default:
            return app ? "" : qsTr("Progress since the game's last save will be lost.");
        }
    }

    function noAnswer(store) {
        //: %1 is the name of a store, such as "GOG".
        return qsTr("%1 doesn't answer").arg(store);
    }

    function catalogueNotDownloaded(address) {
        //: %1 is the address of a catalogue of games and apps, such as "example.org/games".
        return qsTr("The console couldn't download the catalogue of %1.").arg(address);
    }

    function catalogueSilent(address) {
        //: %1 is the address of a catalogue of games and apps, such as "example.org/games".
        return qsTr("The server of %1 doesn't answer.").arg(address);
    }

    // What closing the installation of a game that asks questions undoes.
    readonly property string lostInstallation: qsTr("The game won't be installed. Its questions can be answered again later.")

    // `name` is the game's title, the display's name, the battery's percentage
    // or a version; `count` and `others` are games, or `count` is a player
    // number.
    function notice(kind, name, app, count, others) {
        switch (kind) {
        case Shell.GamesToImport:
            return count > 0 ? qsTr("USB drive connected · %Ln games to import", "", count) : qsTr("USB drive connected · no new games");
        case Shell.ProgramFound:
            //: %1 is the title of a game or an app that the USB drive installs.
            return qsTr("USB drive connected · %1").arg(name);
        case Shell.ProgramsToInstall:
            //: %1 counts games and apps, such as "3 to install".
            return qsTr("USB drive connected · %1").arg(toInstall(count));
        case Shell.CataloguesToAdd:
            //: %1 counts lists of games and apps, such as "2 catalogues to add".
            return qsTr("USB drive connected · %1").arg(toAdd(count));
        case Shell.NoGamesFound:
            return qsTr("USB drive connected · no games found");
        case Shell.DriveUnreadable:
            return qsTr("This USB drive can't be read");
        case Shell.DriveRemoved:
            return qsTr("USB drive removed");
        case Shell.RemovedDuringImport:
            //: %L1 is how many of the %Ln games are on the console.
            return qsTr("USB drive removed · %L1 of %Ln games imported", "", others).arg(count);
        case Shell.ImportFinished:
            if (others === 0)
                return count > 0 ? qsTr("%Ln games imported", "", count) : qsTr("No games imported");
            if (count === 0)
                return qsTr("%Ln games not imported", "", others);
            //: %Ln games are on the console; %L1 others are not.
            return qsTr("%Ln games imported · %L1 not imported", "", count).arg(others);
        case Shell.TransferAdded:
            //: %1 is the title of a game or an app that was downloaded: it is on the console.
            return qsTr("%1 was added").arg(name);
        case Shell.TransferNeedsPlayer:
            //: %1 is the title of a game or an app whose installation waits for the player.
            return qsTr("%1 needs you to continue").arg(name);
        case Shell.TransferFailed:
            //: %1 is the title of a game or an app.
            return qsTr("%1 couldn't be added").arg(name);
        case Shell.NotEnoughSpace:
            return qsTr("Not enough space for these games");
        case Shell.NothingSelected:
            return qsTr("Include a game to import it");
        case Shell.GameBeyondConsole:
            return beyondConsole;
        case Shell.RecipeBusy:
            //: A button cannot install a game or an app yet.
            return qsTr("Wait a moment");
        case Shell.RecipeUnreadable:
            //: What installs a game or an app, on a USB drive or on the console.
            return qsTr("It can't be read");
        case Shell.RecipeLacksDownload:
            //: %1 is the name of a file that must be on the USB drive.
            return qsTr("The USB drive lacks the file %1").arg(name);
        case Shell.RecipeLacksFile:
            //: %1 describes a file that the player owns, such as "Your copy of the game".
            return qsTr("A file is missing: %1").arg(name);
        case Shell.RecipeUnderWay:
            return qsTr("Already in the transfers");
        case Shell.RecipeInstalled:
            return qsTr("Already on the console");
        case Shell.RecipeOtherKind:
            //: An app cannot take the place of a game, nor a game that of an app.
            return qsTr("It can't replace what the console has under the same name");
        case Shell.RecipeOpen:
            return qsTr("Close it before you replace it");
        case Shell.RecipeNoRoom:
            //: About a game or an app that the player wants to install.
            return qsTr("Not enough space to install it");
        case Shell.RecipeOutdated:
            return newerNeeded;
        case Shell.RecipeWithdrawn:
            return withdrawn;
        case Shell.CatalogueUnanswered:
            return qsTr("The catalogue doesn't answer");
        case Shell.RecipeNotGiven:
            //: The server of a catalogue lacks a game or an app that the catalogue lists.
            return qsTr("The catalogue doesn't give this one");
        case Shell.RecipeTooRecent:
            return needsNewerHearth;
        case Shell.RecipeNotDownloaded:
            return notDownloaded;
        case Shell.CatalogueNotAdded:
            return qsTr("The catalogue couldn't be added");
        case Shell.StoreGameNoRoom:
            //: About a game that the player wants to download from a store.
            return qsTr("Not enough space to download it");
        case Shell.StoreGameNotBrought:
            //: %1 is the title of a game of a store.
            return qsTr("%1 couldn't be downloaded").arg(name);
        case Shell.StoreGameNeedsOther:
            //: %1 is the title of a game, which one store sells and the program of another starts.
            return qsTr("%1 needs the program of another store").arg(name);
        case Shell.StoreNoAnswer:
            return noAnswer(name);
        case Shell.StoreNotSignedIn:
            //: %1 is the name of a store, such as "GOG".
            return qsTr("The console couldn't sign in to %1").arg(name);
        case Shell.StoreNotSignedOut:
            //: %1 is the name of a store, such as "GOG".
            return qsTr("The console couldn't sign out of %1").arg(name);
        case Shell.StoreNotRemoved:
            //: %1 is the name of a store, such as "GOG".
            return qsTr("%1 couldn't be removed").arg(name);
        case Shell.HomeDeviceAdded:
            //: %1 is the name of a device that another console of the player added.
            return qsTr("%1 was added to your devices").arg(name);
        case Shell.HomeDeviceRemoved:
            //: %1 is the name of a device that another console of the player removed.
            return qsTr("%1 was removed from your devices").arg(name);
        case Shell.TakenOutOfHome:
            //: %1 is the name of the device that removed this console.
            return qsTr("%1 removed this console from your devices. It keeps its games and saves.").arg(name);
        case Shell.SaveOnItsWay:
            //: While a game starts: %1 is the name of the console that its newest save comes from.
            return qsTr("Your save is coming from %1").arg(name);
        case Shell.NoRoomForSave:
            //: %1 is the title of a game.
            return qsTr("There is no room for the newest save of %1. Free up space to go on from it.").arg(name);
        case Shell.GameSent:
            //: The player sends a game to another console or to a home server: %1 is its name.
            return qsTr("The game is being sent to %1").arg(name);
        case Shell.GameNotSent:
            //: %1 is the name of a console or of a home server.
            return qsTr("The game couldn't be sent to %1").arg(name);
        case Shell.ReceiverIsOff:
            //: %1 is the name of a console or of a home server.
            return qsTr("Turn on %1 to send it this game").arg(name);
        case Shell.NotReturned:
            //: The player chose an earlier save of a game: %1 is its title.
            return qsTr("The save of %1 couldn't be changed").arg(name);
        case Shell.HomeNotChanged:
            return qsTr("Your devices couldn't be changed");
        case Shell.NothingToSupply:
            return qsTr("There is no such file on the USB drive or the console");
        case Shell.BeingInstalled:
            //: %1 is the title of a game or an app.
            return qsTr("%1 is being updated").arg(name);
        case Shell.WaitForImport:
            return qsTr("Wait until the import finishes");
        case Shell.WaitForUpdate:
            return qsTr("Wait until the update finishes");
        case Shell.WaitForInstallation:
            return qsTr("Wait until the installation finishes");
        case Shell.ConnectToUpdate:
            return qsTr("Connect the charger to update");
        case Shell.ConnectToInstall:
            return qsTr("Connect the charger to install");
        case Shell.UpdateFound:
            //: %1 is the version of the system that the update brings.
            return qsTr("Version %1 is on the USB drive, ready to install from Settings\u00a0›\u00a0System").arg(name);
        case Shell.UpdateOnline:
            //: %1 is the version of the system that the update brings.
            return qsTr("Version %1 is available, ready to download from Settings\u00a0›\u00a0System").arg(name);
        case Shell.AppUpdate:
            //: %1 is the title of a game or an app. “Add” is the title of the page that brings games to the console.
            return qsTr("Update available for %1 on the page “Add”").arg(name);
        case Shell.AppUpdates:
            //: “Add” is the title of the page that brings games to the console.
            return qsTr("Updates available for %Ln games and apps on the page “Add”", "", count);
        case Shell.UpdateDamaged:
            return qsTr("The update on this USB drive is damaged");
        case Shell.UpdateReady:
            return qsTr("The system update is ready: restart to finish");
        case Shell.UpdateStopped:
            return qsTr("The system update stopped, and this console is unchanged");
        case Shell.Updated:
            //: %1 is the version of the system that the update brings.
            return qsTr("Updated to version %1").arg(name);
        case Shell.RolledBack:
            //: %1 is the version of the system that the update brings.
            return qsTr("The update to version %1 didn't start, so this console is back on the version before it").arg(name);
        case Shell.Crashed:
            if (app)
                return qsTr("%1 stopped unexpectedly").arg(name);
            //: %1 is the title of a game.
            return qsTr("%1 stopped unexpectedly, and your last save is safe").arg(name);
        case Shell.CrashedUnwatched:
            //: %1 is the title of a game or an app.
            return qsTr("%1 stopped unexpectedly").arg(name);
        case Shell.DisplayLost:
            if (app)
                //: %1 is the title of an app.
                return qsTr("%1 was closed when the display restarted").arg(name);
            //: %1 is the title of a game.
            return qsTr("%1 was closed when the display restarted, and its save was kept").arg(name);
        case Shell.SaveFailed:
            if (app)
                //: %1 is the title of an app.
                return qsTr("%1 was closed because its data couldn't be saved, perhaps because storage is full").arg(name);
            //: %1 is the title of a game.
            return qsTr("%1 was closed because its progress couldn't be saved, perhaps because storage is full").arg(name);
        case Shell.NotSavedStorageFull:
            if (app)
                //: %1 is the title of an app.
                return qsTr("Couldn't save the data of %1: storage is full, so keep the app open and free some space").arg(name);
            //: %1 is the title of a game.
            return qsTr("Couldn't save %1: storage is full, so keep the game open and free some space").arg(name);
        case Shell.NotSaved:
            if (app)
                //: %1 is the title of an app.
                return qsTr("%1 couldn't save its data").arg(name);
            //: %1 is the title of a game.
            return qsTr("%1 couldn't save").arg(name);
        case Shell.ClosedUnsaved:
            if (app)
                //: %1 is the title of an app.
                return qsTr("%1 closed without saving its latest data").arg(name);
            //: %1 is the title of a game.
            return qsTr("%1 closed without saving its latest progress").arg(name);
        case Shell.CrashedUnsaved:
            if (app)
                //: %1 is the title of an app.
                return qsTr("%1 stopped unexpectedly, and its latest data couldn't be saved").arg(name);
            //: %1 is the title of a game.
            return qsTr("%1 stopped unexpectedly, and its latest progress couldn't be saved").arg(name);
        case Shell.ContentUnreadable:
            //: %1 is the title of a game.
            return qsTr("%1 can't be read and may be damaged").arg(name);
        case Shell.DisplayFailed:
            //: %1 is the title of a game.
            return qsTr("%1 couldn't display its picture").arg(name);
        case Shell.StartFailed:
            //: %1 is the title of a game.
            return qsTr("%1 couldn't start").arg(name);
        case Shell.Unresponsive:
            //: %1 is the title of a game.
            return qsTr("%1 stopped responding and was closed").arg(name);
        case Shell.CloseFailed:
            //: %1 is the title of a game.
            return qsTr("%1 couldn't be closed").arg(name);
        case Shell.NotRemoved:
            //: %1 is the title of a game.
            return qsTr("%1 couldn't be removed").arg(name);
        case Shell.SaveNotDeleted:
            return qsTr("The save couldn't be deleted");
        case Shell.DriveRemovedInGame:
            //: %1 is the title of a game.
            return qsTr("%1 was closed because its drive was removed").arg(name);
        case Shell.ConnectDrive:
            if (name === "")
                return qsTr("Connect the drive this game is on to play it");
            //: %1 is the name of a drive, such as "Samsung T7".
            return qsTr("Connect the drive %1 to play this game").arg(name);
        case Shell.DriveReady:
            return qsTr("The drive is ready, and new games go to it");
        case Shell.DriveNotPrepared:
            return qsTr("The drive couldn't be prepared for games");
        case Shell.DriveEjected:
            return qsTr("The drive can be removed now");
        case Shell.DriveNotEjected:
            return qsTr("The drive couldn't be ejected");
        case Shell.DriveNotForgotten:
            return qsTr("The drive couldn't be forgotten");
        case Shell.GamesDriveUnreadable:
            return qsTr("The games on the drive can't be read");
        case Shell.WaitForDrive:
            return qsTr("Wait until the drive is ready");
        case Shell.DiscNotChanged:
            //: The player chose another disc of the open game, which could not be read.
            return qsTr("The disc couldn't be changed");
        case Shell.SleepFailed:
            return qsTr("The console couldn't go to sleep");
        case Shell.RestartFailed:
            return qsTr("The console couldn't restart");
        case Shell.PowerOffFailed:
            return qsTr("The console couldn't power off");
        case Shell.ResetFailed:
            return qsTr("The console couldn't be reset");
        case Shell.ClockFailed:
            return qsTr("The console couldn't set its clock");
        case Shell.LanguageFailed:
            return qsTr("The console couldn't change its language");
        case Shell.NowOnThisScreen:
            return qsTr("Now showing on this screen");
        case Shell.NowOnExternalScreen:
            return qsTr("Now showing on the external display");
        case Shell.NowOnDisplay:
            //: %1 is the name of a display, such as "Samsung S90".
            return qsTr("Now showing on %1").arg(name);
        case Shell.SoundOnSpeakers:
            return qsTr("Sound: console speakers");
        case Shell.SoundOnHeadphones:
            return qsTr("Sound: headphones");
        case Shell.SoundOnTv:
            return qsTr("Sound: TV");
        case Shell.SoundOnDevice:
            //: %1 is the name of the headphones, the speaker or the TV that
            //: the sound comes out of.
            return qsTr("Sound: %1").arg(name);
        case Shell.SwitchFailed:
            return qsTr("The console couldn't switch screens");
        case Shell.ProfileNotAdded:
            return qsTr("The profile couldn't be added");
        case Shell.ProfileNotChanged:
            return qsTr("The profile couldn't be changed");
        case Shell.ProfileNotRemoved:
            return qsTr("The profile couldn't be deleted");
        case Shell.BatteryLow:
            //: %1 is a percentage.
            return qsTr("Battery low: %1 %").arg(name);
        case Shell.BatteryAlmostEmpty:
            //: %1 is a percentage.
            return qsTr("Battery almost empty: %1 %").arg(name);
        case Shell.Charging:
            //: %1 is a percentage.
            return qsTr("Charging: %1 %").arg(name);
        case Shell.Charged:
            return qsTr("Battery charged");
        case Shell.ControllerConnected:
            //: %1 is the number of a player, from 1.
            return qsTr("Controller %L1 connected").arg(count);
        case Shell.ControllerDisconnected:
            //: %1 is the number of a player, from 1.
            return qsTr("Controller %L1 disconnected").arg(count);
        case Shell.NetworkSetsClock:
            return networkSetsClock;
        case Shell.NetworkNeedsAccount:
            return qsTr("The console can't join a network that needs a user account");
        case Shell.NetworkTooOld:
            return qsTr("The console can't join a network whose protection is too old");
        case Shell.WifiBlocked:
            return wifiBlocked;
        case Shell.BluetoothOff:
            return bluetoothOff;
        case Shell.BluetoothNeeded:
            return bluetoothNeeded;
        case Shell.DeviceConnecting:
            return connecting;
        case Shell.WaitForDevice:
            return waitForDevice;
        case Shell.DeviceNotForgotten:
            return qsTr("The device couldn't be forgotten");
        case Shell.CloseToTest:
            return closeToTest.arg(name);
        case Shell.CloseFirst:
            return closeFirst.arg(name);
        case Shell.GameClosing:
            return gameClosing.arg(name);
        case Shell.TestFailed:
            return qsTr("The controller's buttons can't be tested right now");
        default:
            return "";
        }
    }
}

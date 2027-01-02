pragma Singleton

import QtQuick
import BathynomOS.Companion

// What the app says.
QtObject {
    readonly property string prepareGames: qsTr("Prepare games")
    readonly property string settings: qsTr("Settings")
    readonly property string dropGames: qsTr("Drop your games here")
    readonly property string whatItDoes: qsTr("They become files that your console recognises, with their title and cover. Your own files are never changed.")
    readonly property string looking: qsTr("Looking for games…")
    readonly property string chooseFolder: qsTr("Choose a folder")
    readonly property string chooseFiles: qsTr("Choose files")
    //: Before the buttons "Files" and "Folder".
    readonly property string add: qsTr("Add")
    readonly property string files: qsTr("Files")
    readonly property string folder: qsTr("Folder")
    readonly property string changeTitle: qsTr("Change the title")
    readonly property string chooseCover: qsTr("Choose the cover")
    //: Adds a translation of the game made by fans, from a file.
    readonly property string addTranslation: qsTr("Add a translation")
    readonly property string removeTranslation: qsTr("Remove the translation")
    //: Adds files to those that an extension turns into one game.
    readonly property string addFiles: qsTr("Add files")
    //: Above the updates and the add-ons of a game.
    readonly property string withGame: qsTr("With this game")
    readonly property string addOn: qsTr("Add-on")
    //: Above the names of the extensions that turn files into a game.
    readonly property string madeWith: qsTr("Made with")
    //: The kind of files to choose from.
    readonly property string pictureFiles: qsTr("Pictures")
    //: The kind of files to choose from.
    readonly property string patches: qsTr("Translations")
    //: Before the name of a USB drive, a memory card or a folder.
    readonly property string writeTo: qsTr("Write to")
    readonly property string otherFolder: qsTr("Another folder…")
    readonly property string noDrive: qsTr("No USB drive or memory card")
    readonly property string tooBig: qsTr("Not enough space")
    readonly property string cancel: qsTr("Cancel")
    readonly property string save: qsTr("Save")
    readonly property string preparing: qsTr("Preparing games")
    //: Above the games that are prepared after this one.
    readonly property string next: qsTr("Next")
    readonly property string stop: qsTr("Stop")
    readonly property string plugItIn: qsTr("Plug it into your console, which will offer to add them.")
    readonly property string prepareOthers: qsTr("Prepare other games")

    readonly property string missingTitle: qsTr("A file is needed")
    readonly property string missingText: qsTr("It is asked for once, and stays on this computer.")
    readonly property string choose: qsTr("Choose")
    //: Starts the work without the games that need a file.
    readonly property string prepareWithoutThem: qsTr("Prepare the others")
    readonly property string continues: qsTr("Continue")

    readonly property string back: qsTr("Back")
    readonly property string ownPicture: qsTr("Use a picture of mine")
    //: The title of a game, to search for.
    readonly property string title: qsTr("Title")
    readonly property string search: qsTr("Search")
    readonly property string game: qsTr("Game")
    readonly property string useCover: qsTr("Use this cover")
    readonly property string covers: qsTr("Covers")
    //: The name of a site where players share covers.
    readonly property string coverSite: qsTr("SteamGridDB")
    readonly property string coverSiteText: qsTr("Offers covers, one game at a time")
    //: The key that SteamGridDB gives to each player.
    readonly property string coverKey: qsTr("Your key")
    readonly property string coverKeyText: qsTr("Free, to create on the site of SteamGridDB")
    readonly property string getKey: qsTr("Get a key")
    readonly property string developer: qsTr("Developer")
    readonly property string developerMode: qsTr("Developer mode")
    readonly property string developerText: qsTr("Lets you add extensions, which turn other files into games")
    readonly property string addExtension: qsTr("Add an extension")
    readonly property string addExtensionText: qsTr("It acts with your rights on this computer. Add only those whose author you know.")
    //: A place on the internet that publishes extensions.
    readonly property string addRepository: qsTr("Add a repository")
    readonly property string addRepositoryText: qsTr("Its extensions are installed and updated from here. Add only those whose author you know.")
    readonly property string repositoryAddress: qsTr("Address of the repository")
    readonly property string privateRepository: qsTr("If this repository is private, create a key that can only read it, then paste it here. On the page that opens, choose “Only select repositories”, then this one.")
    readonly property string isPrivate: qsTr("Private repository")
    readonly property string repositoryKey: qsTr("Access key")
    readonly property string repositoryKeyText: qsTr("It is kept with the passwords of this computer.")
    readonly property string createKey: qsTr("Create the key")
    readonly property string changeKey: qsTr("Change the key")
    //: Reads the list of a repository again.
    readonly property string check: qsTr("Check")
    readonly property string checking: qsTr("Checking…")
    readonly property string updateByItself: qsTr("Update automatically")
    readonly property string updateByItselfText: qsTr("When the app opens")
    readonly property string install: qsTr("Install")
    readonly property string update: qsTr("Update")
    readonly property string forgetText: qsTr("Its extensions stay, and are no longer updated.")
    readonly property string extensions: qsTr("Extensions")
    readonly property string adding: qsTr("Adding…")
    readonly property string remove: qsTr("Remove")
    readonly property string optional: qsTr("Optional")
    readonly property string needed: qsTr("Needed to prepare games")
    readonly property string removeText: qsTr("The files that you chose for it are forgotten, and stay where they are.")
    readonly property string useExtension: qsTr("Use this extension")
    readonly property string notOpened: qsTr("The app can't open its folder on this computer. Your settings aren't kept.")
    readonly property string otherWindow: qsTr("The app is already open in another window. Change the settings there.")

    function pictures(count: int): string {
        return qsTr("%Ln pictures on SteamGridDB", "", count);
    }

    function by(author: string): string {
        //: %1 is the name of whoever made a cover.
        return qsTr("by %1").arg(author);
    }

    // Why there is no cover.
    function obstacle(obstacle: int): string {
        switch (obstacle) {
        case Covers.Key:
            return qsTr("SteamGridDB doesn't accept your key. Check it in the settings.");
        case Covers.Busy:
            return qsTr("SteamGridDB is busy. Try again in a moment.");
        case Covers.Unreachable:
            return qsTr("SteamGridDB can't be reached. Check your connection.");
        case Covers.NoGame:
            return qsTr("No game has this title. Try another one.");
        case Covers.NoCover:
            return qsTr("This game has no cover yet");
        case Covers.NoPicture:
            return qsTr("This picture can't be used as a cover");
        default:
            return "";
        }
    }

    function neededBy(extension: string, games: int): string {
        //: %1 is the name of an extension.
        return qsTr("%1 needs it for %Ln games", "", games).arg(extension);
    }

    // Why a repository was not added, or does not give its extensions.
    function failure(failure: int): string {
        switch (failure) {
        case Repositories.WrongAddress:
            return qsTr("This isn't the address of a repository");
        case Repositories.AlreadyThere:
            return qsTr("This repository is already there");
        case Repositories.Closed:
            return qsTr("This repository can't be found. If it is private, check that the key gives access to it.");
        case Repositories.Empty:
            return qsTr("No extensions were found at this address");
        case Repositories.Key:
            return qsTr("This repository doesn't accept the key");
        case Repositories.Busy:
            return qsTr("This repository is busy. Try again in a moment.");
        case Repositories.Unreachable:
            return qsTr("This repository can't be reached. Check your connection.");
        case Repositories.Invalid:
            return qsTr("The list of this repository can't be read");
        case Repositories.NeedsNewer:
            return qsTr("This repository needs a newer version of the app");
        case Repositories.Damaged:
            return qsTr("The download is damaged. Try again.");
        case Repositories.NotInstalled:
            return qsTr("The extension couldn't be installed");
        case Repositories.NoPasswords:
            return qsTr("The passwords of this computer can't be opened");
        default:
            return "";
        }
    }

    function checked(time: var, updates: bool): string {
        const shown = Qt.formatTime(time, Qt.locale(), Locale.ShortFormat);
        if (updates)
            //: %1 is the time of day.
            return qsTr("Updates available, checked at %1").arg(shown);
        //: %1 is the time of day.
        return qsTr("Up to date, checked at %1").arg(shown);
    }

    function version(version: string): string {
        //: %1 is the version of an extension: "Version 1.2".
        return qsTr("Version %1").arg(version);
    }

    function removal(name: string): string {
        //: %1 is the name of an extension, of a repository or of an add-on.
        return qsTr("Remove %1?").arg(name);
    }

    function ofFiles(files: int, bytes: real): string {
        //: %1 is the size of all the files: "3 files, 1.1 GB".
        return qsTr("%Ln files, %1", "", files).arg(size(bytes));
    }

    // Why an extension was not added; empty when it was.
    function refusal(refusal: int, detail: string): string {
        switch (refusal) {
        case Options.NotAPlugin:
            return qsTr("This file isn't an extension");
        case Options.Damaged:
            return qsTr("This extension is damaged");
        case Options.TooLarge:
            return qsTr("This extension is too large");
        case Options.Invalid:
            //: %1 is what is wrong, in English, for whoever wrote the extension.
            return qsTr("This extension can't be used: %1").arg(detail);
        case Options.NotKept:
            return qsTr("The extension couldn't be added. Check the space on this computer.");
        default:
            return "";
        }
    }

    function found(count: int): string {
        return qsTr("%Ln games found", "", count);
    }

    // What goes with a game, the newest update first.
    function beside(parts: var): string {
        const updates = parts.filter(part => part.kind === Preparation.Update);
        const addOns = parts.length - updates.length;
        if (!addOns)
            //: %1 is the version of an update that goes with a game.
            return updates.length ? qsTr("With update %1").arg(updates[0].version) : "";
        if (!updates.length)
            return qsTr("With %Ln add-ons", "", addOns);
        //: %1 is the version of an update that goes with a game.
        return qsTr("With update %1 and %Ln add-ons", "", addOns).arg(updates[0].version);
    }

    function updateTo(version: string): string {
        //: %1 is the version of an update of a game.
        return qsTr("Update %1").arg(version);
    }

    // What the player added without its game.
    function withoutGame(kind: int, version: string): string {
        if (kind === Preparation.AddOn)
            return qsTr("Add-on, its game is missing");
        //: %1 is the version of an update of a game.
        return qsTr("Update %1, its game is missing").arg(version);
    }

    function notAdded(count: int): string {
        return qsTr("%Ln files not added", "", count);
    }

    function notPrepared(count: int): string {
        return qsTr("%Ln games not prepared", "", count);
    }

    // The button that starts the work.
    function prepare(count: int, bytes: real): string {
        //: %1 is the size of all the games: "Prepare 33 games, 41 GB".
        return qsTr("Prepare %Ln games, %1", "", count).arg(size(bytes));
    }

    function ready(count: int, name: string): string {
        if (count === 0)
            return qsTr("No game was prepared");
        //: %1 is the name of a USB drive, a memory card or a folder.
        return qsTr("%Ln games ready on “%1”", "", count).arg(name);
    }

    function place(place: int, count: int): string {
        //: "Game 5 of 33".
        return qsTr("Game %1 of %2").arg(place).arg(count);
    }

    function done(bytes: real, all: real): string {
        //: How much is done: "11 GB of 41 GB".
        return qsTr("%1 of %2").arg(size(bytes)).arg(size(all));
    }

    function left(seconds: int): string {
        if (seconds < 0)
            return "";
        if (seconds < 60)
            return qsTr("Less than a minute");
        const minutes = Math.round(seconds / 60);
        if (minutes < 60)
            return qsTr("About %Ln minutes", "", minutes);
        return qsTr("About %Ln hours", "", Math.round(minutes / 60));
    }

    function drive(drive: var): string {
        //: %1 is the name of a USB drive or a memory card, %2 a size: "GAMES, 58 GB free".
        return drive.free < 0 ? drive.name : qsTr("%1, %2 free").arg(drive.name).arg(size(drive.free));
    }

    function about(system: string, bytes: real): string {
        const name = Words.system(system);
        //: %1 is the name of a console, %2 a size: "GameCube, 1.1 GB".
        return name ? qsTr("%1, %2").arg(name).arg(size(bytes)) : size(bytes);
    }

    function size(bytes: real): string {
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

    // The product's own name, which some regions change; empty for a program made for the
    // console, which has none, and the id of one that an engine declares.
    function system(id: string): string {
        switch (id) {
        case "gba":
            return qsTr("Game Boy Advance");
        case "gb":
            return qsTr("Game Boy");
        case "gbc":
            return qsTr("Game Boy Color");
        case "nes":
            return qsTr("NES");
        case "snes":
            return qsTr("Super NES");
        case "md":
            return qsTr("Mega Drive");
        case "sms":
            return qsTr("Master System");
        case "gg":
            return qsTr("Game Gear");
        case "ps1":
            return qsTr("PlayStation");
        case "nds":
            return qsTr("Nintendo DS");
        case "3ds":
            return qsTr("Nintendo 3DS");
        case "psp":
            return qsTr("PlayStation Portable");
        case "gc":
            return qsTr("GameCube");
        case "wii":
            return qsTr("Wii");
        case "dc":
            return qsTr("Dreamcast");
        case "pc":
            return qsTr("PC");
        case "native":
            return "";
        default:
            return id;
        }
    }

    // `detail` is a sentence of an extension, or its name.
    function problem(problem: int, detail: string): string {
        switch (problem) {
        case Preparation.Damaged:
            return qsTr("This file is damaged or incomplete");
        case Preparation.Encrypted:
            return qsTr("This file is encrypted");
        case Preparation.Unknown:
            return qsTr("This format isn't recognised");
        case Preparation.NoGame:
            return qsTr("There is no game in this folder");
        case Preparation.Changed:
            return qsTr("The files of this game have changed since it was added");
        case Preparation.AlreadyThere:
            return qsTr("This game is already there");
        case Preparation.SameGame:
            return qsTr("This game is twice in the list");
        case Preparation.TooManyFiles:
            return qsTr("This game has too many files");
        case Preparation.NoTitle:
            return qsTr("This game needs a title");
        case Preparation.WrongPicture:
            return qsTr("This picture can't be used as a cover");
        case Preparation.WrongPatch:
            return qsTr("This translation is for another version of the game");
        case Preparation.OutputInGame:
            return qsTr("The games can't be written in a folder of this game");
        case Preparation.NoRoom:
            return qsTr("Not enough space");
        case Preparation.NotWritten:
            return qsTr("It couldn't be written");
        case Preparation.Said:
            return detail;
        case Preparation.PluginFailed:
            //: %1 is the name of an extension.
            return qsTr("%1 couldn't make a game of it").arg(detail);
        case Preparation.NotForThisComputer:
            //: %1 is the name of an extension.
            return qsTr("%1 doesn't work on this computer").arg(detail);
        case Preparation.Unfinished:
            //: %1 is the name of an extension.
            return qsTr("%1 needs another extension to finish").arg(detail);
        case Preparation.NotTogether:
            return qsTr("These files can't be made into one game");
        default:
            return qsTr("It couldn't be read");
        }
    }
}

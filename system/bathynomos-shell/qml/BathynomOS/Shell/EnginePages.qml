pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// The pages about the engines that the player brings: their list, those on the USB
// drives and in the catalogues, the page of one, and the files that it needs.
Item {
    id: root

    required property ShellController shell
    required property Metrics metrics
    // Whether the focused row is drawn focused.
    required property bool showsFocus
    readonly property bool inList: shell.settingsPlace === Shell.AtEngines
    readonly property bool inFound: shell.settingsPlace === Shell.AtAddEngine
    readonly property bool inEngine: shell.settingsPlace === Shell.AtEngine
    readonly property bool inFiles: shell.settingsPlace === Shell.AtEngineFiles
    readonly property bool inFolder: inFiles && shell.engineFilesPage >= Shell.ReadingFolder
    // Whether nothing on the page takes the focus.
    readonly property bool empty: inFound && shell.foundEngines.length === 0 || inFiles && shell.engineFilesPage === Shell.NoDriveForFiles
    readonly property var engine: shell.shownEngine
    readonly property var focusedEngine: inList ? shell.engines[shell.settingsPageFocus - 1] ?? null : null
    readonly property bool onChoice: inList && shell.settingsPageFocus > shell.engines.length
    readonly property var focusedChoice: onChoice ? shell.chosenEngines[shell.settingsPageFocus - shell.engines.length - 1] ?? null : null
    readonly property var focusedFound: inFound ? shell.foundEngines[shell.settingsPageFocus] ?? null : null
    readonly property string addEngine: qsTr("Add an engine")
    readonly property string removeEngine: qsTr("Remove this engine")
    //: Files that an engine needs, on a USB drive.
    readonly property string importFiles: qsTr("Import files")
    readonly property bool onImport: inEngine && shell.settingsPageFocus === 0
    readonly property var focusedFile: inFiles && shell.focusedFile.name !== undefined ? shell.focusedFile : null
    readonly property string focusName: {
        if (focusedChoice)
            return Strings.platform(focusedChoice.system, "");
        if (inList)
            return focusedEngine?.name ?? addEngine;
        if (inFound)
            return focusedFound?.name ?? "";
        if (inFiles)
            return focusedFile ? fileName(focusedFile) : importFiles;
        return onImport ? importFiles : removeEngine;
    }
    readonly property string focusText: {
        if (inFiles && focusedFile?.failure >= 0)
            return Strings.fileFailure(focusedFile.failure);
        if (inFiles && shell.engineFilesPage === Shell.FolderCut)
            //: %1 is the name of an engine.
            return qsTr("This folder holds too many files to show them all. Put those that %1 needs in a folder of their own.").arg(engine.name ?? "");
        if (inFiles || onImport)
            //: %1 is the name of an engine.
            return qsTr("Choose the files that %1 needs. BathynomOS doesn't look at what they are.").arg(engine.name ?? "");
        if (inEngine)
            return qsTr("Its games stay on the console with their saves.");
        if (focusedChoice)
            return qsTr("It runs the next game that you start. Each engine keeps its own saves.");
        if (focusedEngine)
            return about(focusedEngine);
        if (focusedFound?.failure >= 0)
            return Strings.engineFailure(focusedFound.failure);
        if (focusedFound?.other)
            return Strings.sameGames.arg(focusedFound.other);
        if (focusedFound?.lacks)
            return Strings.lacksDownload.arg(focusedFound.lacks);
        if (focusedFound?.address)
            return Strings.fromCatalogue.arg(onOneLine(focusedFound.address));
        if (focusedFound)
            return Strings.systems(focusedFound.systems);
        return inList ? qsTr("From a USB drive or your catalogues. On a drive, the name of its file ends in .bathynomos-engine or .bathynomos-recipe.") : "";
    }
    // What stands in the place of the engines while there are none.
    readonly property string noneFound: {
        switch (shell.engineDrives) {
        case Shell.NoDrives:
            return qsTr("Plug in a USB drive that holds an engine.");
        case Shell.ReadingDrives:
            return qsTr("Reading the USB drive");
        default:
            return qsTr("No engine on the USB drive.");
        }
    }

    // As much of an address as leaves the rows their room on a narrow screen. The page of
    // the catalogue shows it whole.
    function onOneLine(address) {
        // A call does not make a binding follow the font.
        void body.font;
        return body.elidedText(address, Text.ElideRight, width - 2 * metrics.rowPadding);
    }

    // What an installed engine runs, or why it can't be used.
    function about(engine) {
        switch (engine.problem) {
        case Shell.EngineNeedsNewerBathynomos:
            return qsTr("It needs a newer BathynomOS.");
        case Shell.EngineTakesSameGames:
            //: %1 is the name of another engine.
            return qsTr("It takes the same games as %1. Remove one of them.").arg(engine.other);
        case Shell.EngineHasMistake:
            return qsTr("Its description has a mistake.");
        default:
            return Strings.systems(engine.systems);
        }
    }

    function foundRow(engine) {
        const refused = engine.failure >= 0 || engine.other !== "" || engine.lacks !== "";
        const row = {
            text: engine.name,
            detail: refused ? Strings.unusable : engine.catalogue || Strings.systems(engine.systems),
            held: refused || engine.held,
            busy: engine.opening
        };
        if (!refused && engine.held && shell.blocker >= 0)
            row.detail = blocker;
        if (engine.copied >= 0)
            row.value = Strings.share(engine.copied, engine.total);
        else if (engine.coming)
            row.value = Strings.beingAdded;
        else if (engine.failure < 0 && !engine.catalogue)
            row.value = Strings.size(engine.size);
        return row;
    }

    // The engines, then the systems that several run.
    readonly property var listed: [...shell.engines.map(engine => ({
                    text: engine.name,
                    value: engine.problem === Shell.NoProblem ? Strings.systems(engine.systems) : Strings.unusable,
                    opensPage: true
                })), ...shell.chosenEngines.map(choice => ({
                    text: Strings.platform(choice.system, ""),
                    value: choice.engine || "BathynomOS",
                    opensPage: false
                }))]

    // What the page of an engine tells, then what it does.
    readonly property var engineRows: {
        if (!inEngine)
            return [];
        const rows = [
            {
                text: engine.problem === Shell.NoProblem ? qsTr("Runs") : Strings.unusable,
                value: about(engine)
            }
        ];
        if (engine.network)
            rows.push({
                //: The console's network, which an engine uses.
                text: qsTr("Network"),
                //: The network, by an engine.
                value: qsTr("Used")
            });
        if (engine.measurable)
            rows.push({
                text: qsTr("Space used"),
                value: Strings.measured(engine.size)
            });
        if (engine.takesFiles)
            rows.push({
                text: importFiles,
                value: engine.copied >= 0 ? Strings.share(engine.copied, engine.total) : "",
                opensPage: true
            });
        rows.push({
            text: removeEngine,
            value: engine.held ? blocker : "",
            held: engine.held
        });
        return rows;
    }

    // The name of a file, a folder or a drive.
    function fileName(file) {
        return file.name || Strings.drive("");
    }

    // The drives, or what the folder holds.
    readonly property var fileRows: shell.engineFiles.map(file => ({
                icon: !inFolder ? "usb" : file.folder ? "folder" : "file",
                text: fileName(file),
                detail: file.failure >= 0 ? Strings.fileFailure(file.failure) : "",
                value: file.size >= 0 ? Strings.size(file.size) : "",
                checked: file.chosen
            }))
    readonly property var importRow: {
        if (engine.copied >= 0)
            return {
                icon: "download-simple",
                text: qsTr("Importing files"),
                value: Strings.share(engine.copied, engine.total)
            };
        const chosen = shell.chosenFiles;
        const row = {
            icon: "download-simple",
            text: chosen > 0 ? qsTr("Import %Ln files", "", chosen) : importFiles,
            value: chosen > 0 ? Strings.size(shell.chosenFilesSize) : "",
            held: chosen === 0 || (engine.held ?? false)
        };
        if (engine.held)
            row.detail = blocker;
        return row;
    }
    // What stands under the rows of the page that imports, when it has nothing to list.
    readonly property string noFile: {
        if (!inFiles || fileRows.length > 0)
            return "";
        switch (shell.engineFilesPage) {
        case Shell.NoDriveForFiles:
            return qsTr("Plug in the USB drive that holds the files.");
        case Shell.ReadingFolder:
            return qsTr("Reading the USB drive");
        case Shell.UnreadableFolder:
            return qsTr("This folder can't be read.");
        default:
            return qsTr("This folder is empty.");
        }
    }

    // Why the open game keeps an engine as it is.
    readonly property string blocker: {
        if (shell.blocker < 0)
            return "";
        const reason = shell.blockerCloses ? Strings.gameClosing : Strings.closeFirst;
        return reason.arg(shell.titleName(shell.blocker));
    }

    FontMetrics {
        id: body

        font: none.font
    }

    RowList {
        id: list

        width: parent.width
        height: parent.height
        visible: root.inList
        metrics: root.metrics
        focusIndex: root.inList ? root.shell.settingsPageFocus : -1

        MenuRow {
            id: add

            y: list.topOf(this)
            width: list.width
            headerHeight: root.metrics.headingLine + root.metrics.space4
            metrics: root.metrics
            text: root.addEngine
            opensPage: true
            focused: list.focusIndex === 0 && root.showsFocus

            UiText {
                x: root.metrics.rowPadding
                y: -add.headerHeight
                metrics: root.metrics
                textStyle: UiText.Heading
                text: Strings.engines
            }
        }

        Repeater {
            model: root.inList ? root.listed : []

            delegate: MenuRow {
                id: row

                required property int index
                required property var modelData
                readonly property bool headed: index === root.shell.engines.length

                y: list.topOf(this)
                width: list.width
                gapAbove: headed ? root.metrics.space4 : 0
                headerHeight: headed ? root.metrics.captionLine + root.metrics.space2 : 0
                metrics: root.metrics
                text: modelData.text
                textElide: Text.ElideRight
                value: modelData.value
                // The explanation names every system of an engine.
                valueLines: 2
                opensPage: modelData.opensPage
                focused: list.focusIndex === index + 1 && root.showsFocus

                UiText {
                    x: root.metrics.rowPadding
                    y: -row.headerHeight
                    visible: row.headed
                    metrics: root.metrics
                    textStyle: UiText.Caption
                    color: Tokens.textSecondary
                    text: qsTr("Which engine runs")
                }
            }
        }
    }

    ChoicePage {
        width: parent.width
        height: parent.height
        visible: root.inFound
        metrics: root.metrics
        title: root.addEngine
        rows: root.inFound ? root.shell.foundEngines.map(engine => root.foundRow(engine)) : []
        focusIndex: root.focusedFound ? root.shell.settingsPageFocus : -1
        showsFocus: root.showsFocus
    }

    UiText {
        id: none

        x: root.metrics.rowPadding
        y: root.metrics.headingLine + root.metrics.space4
        width: parent.width - 2 * x
        visible: root.inFound && root.shell.foundEngines.length === 0
        metrics: root.metrics
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        text: root.noneFound
    }

    ChoicePage {
        id: filesPage

        width: parent.width
        height: parent.height
        visible: root.inFiles
        metrics: root.metrics
        title: root.shell.engineFolder || root.importFiles
        rows: root.inFolder ? [root.importRow, ...root.fileRows] : root.fileRows
        focusIndex: root.inFiles && !root.empty ? root.shell.settingsPageFocus : -1
        showsFocus: root.showsFocus
    }

    UiText {
        x: root.metrics.rowPadding
        y: filesPage.rowsBottom + root.metrics.space4
        width: parent.width - 2 * x
        visible: root.noFile !== ""
        metrics: root.metrics
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        text: root.noFile
    }

    UiText {
        x: root.metrics.rowPadding
        width: parent.width - 2 * x
        visible: root.inEngine
        metrics: root.metrics
        textStyle: UiText.Heading
        elide: Text.ElideRight
        text: root.engine.name ?? ""
    }

    RowList {
        id: enginePage

        y: root.metrics.headingLine + root.metrics.space4
        width: parent.width
        height: parent.height - y
        visible: root.inEngine
        metrics: root.metrics
        // The last rows are those that take the focus.
        focusIndex: root.inEngine ? root.engineRows.length - (root.onImport ? 2 : 1) : -1

        Repeater {
            model: root.engineRows

            delegate: MenuRow {
                required property int index
                required property var modelData

                y: enginePage.topOf(this)
                width: enginePage.width
                metrics: root.metrics
                text: modelData.text
                value: modelData.value
                cycles: false
                opensPage: modelData.opensPage ?? false
                held: modelData.held ?? false
                focused: enginePage.focusIndex === index && root.showsFocus
            }
        }
    }
}

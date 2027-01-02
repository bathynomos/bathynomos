pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls
import QtQuick.Dialogs
import QtQuick.Layouts
import BathynomOS.Companion

// The games found: which ones to prepare, what to change, and where to write them.
ColumnLayout {
    id: root

    required property Preparation preparation

    // The number of the game that a dialog is about.
    property int asked: -1

    readonly property var drive: preparation.drives[preparation.drive] ?? null
    readonly property bool tooBig: drive !== null && drive.free >= 0 && preparation.size > drive.free

    signal folderAsked
    signal filesAsked
    // SteamGridDB may have covers of this game.
    signal coversAsked(game: int, title: string, titleAbroad: string)

    function takeFocus(): void {
        list.forceActiveFocus();
    }

    // Takes the cover from a file.
    function chooseCover(game: int): void {
        asked = game;
        coverDialog.open();
    }

    // Opens a dialog about the current game.
    function ask(dialog: var): void {
        asked = list.currentItem.number;
        dialog.open();
    }

    spacing: 0

    RowLayout {
        Layout.fillWidth: true
        Layout.fillHeight: true
        spacing: 0

        ColumnLayout {
            Layout.margins: Tokens.space5
            Layout.bottomMargin: 0
            spacing: Tokens.space3

            RowLayout {
                spacing: Tokens.space2

                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 0

                    Label {
                        Layout.fillWidth: true
                        text: Words.prepareGames
                        font.pointSize: Application.font.pointSize * Tokens.title
                        font.weight: Tokens.strong
                        elide: Text.ElideRight
                    }
                    Label {
                        visible: root.preparation.looking || root.preparation.games > 0
                        text: root.preparation.looking ? Words.looking : Words.found(root.preparation.games)
                        opacity: Tokens.quiet
                    }
                }
                ActionButton {
                    visible: root.preparation.looking
                    text: Words.stop
                    glyph: "stop"
                    onClicked: root.preparation.stop()
                }
                Label {
                    text: Words.add
                    opacity: Tokens.quiet
                }
                ActionButton {
                    text: Words.files
                    glyph: "files"
                    onClicked: root.filesAsked()
                }
                ActionButton {
                    text: Words.folder
                    glyph: "folder"
                    onClicked: root.folderAsked()
                }
            }
            ListView {
                id: list

                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                focus: true
                activeFocusOnTab: true
                model: root.preparation
                boundsBehavior: Flickable.StopAtBounds

                ScrollBar.vertical: ScrollBar {}
                delegate: ItemDelegate {
                    id: game

                    required property int index
                    required property int number
                    required property string title
                    required property string system
                    required property real size
                    required property url cover
                    required property bool chosen
                    required property string patch
                    required property var ways
                    required property int way
                    required property bool several
                    required property int files
                    required property var beside
                    required property int kind
                    required property string version
                    required property string titleAbroad

                    width: ListView.view.width
                    height: Tokens.row
                    leftPadding: Tokens.space2
                    rightPadding: Tokens.space4
                    topPadding: 0
                    bottomPadding: 0
                    highlighted: ListView.isCurrentItem
                    Accessible.name: title
                    onClicked: {
                        list.currentIndex = index;
                        list.forceActiveFocus();
                    }

                    Rectangle {
                        anchors.fill: parent
                        visible: game.ListView.isCurrentItem && list.activeFocus
                        radius: Tokens.radius
                        color: "transparent"
                        border.width: Tokens.ring
                        border.color: Look.palette.accent
                    }

                    contentItem: RowLayout {
                        spacing: Tokens.space2
                        opacity: game.chosen ? 1 : Tokens.quiet

                        CheckBox {
                            function follow(): void {
                                checked = Qt.binding(() => game.chosen);
                            }

                            // The space bar does it for the current game.
                            focusPolicy: Qt.NoFocus
                            Accessible.name: game.title
                            Component.onCompleted: follow()
                            onToggled: {
                                root.preparation.choose(game.number, checked);
                                follow();
                            }
                        }
                        GameRow {
                            Layout.fillWidth: true
                            title: game.title
                            system: game.system
                            size: game.size
                            cover: game.cover
                            beside: game.beside
                            kind: game.kind
                            version: game.version
                        }
                    }
                }
                Keys.onSpacePressed: {
                    const game = currentItem;
                    if (game)
                        root.preparation.choose(game.number, !game.chosen);
                }
            }
            ProblemList {
                Layout.fillWidth: true
                Layout.fillHeight: false
                Layout.bottomMargin: Tokens.space3
                problems: root.preparation.problems
                heading: Words.notAdded(root.preparation.problems.length)
            }
        }
        GamePane {
            Layout.fillHeight: true
            Layout.preferredWidth: Tokens.pane
            visible: list.currentItem !== null
            game: list.currentItem
            onTitleAsked: {
                root.asked = game.number;
                titleDialog.show(game.title);
            }
            onCoverAsked: {
                if (Options.covers && Options.coverKey)
                    root.coversAsked(game.number, game.title, game.titleAbroad);
                else
                    root.chooseCover(game.number);
            }
            onPatchAsked: root.ask(patchDialog)
            onPatchRemoved: root.preparation.patch(game.number, "")
            onFilesAsked: root.ask(filesDialog)
            onTakenAway: beside => root.preparation.takeAway(game.number, beside)
            onWayChosen: way => root.preparation.chooseWay(game.number, way)
        }
    }
    Rectangle {
        Layout.fillWidth: true
        Layout.preferredHeight: Tokens.bar
        color: Qt.alpha(Look.palette.windowText, Tokens.sunken)

        RowLayout {
            anchors {
                fill: parent
                leftMargin: Tokens.space5
                rightMargin: Tokens.space5
            }
            spacing: Tokens.space3

            Glyph {
                glyph: "drive"
            }
            Label {
                text: Words.writeTo
                opacity: Tokens.quiet
            }
            Choice {
                id: destination

                // The last one names a folder.
                readonly property int other: root.preparation.drives.length

                function follow(): void {
                    currentIndex = Qt.binding(() => root.preparation.drive);
                }

                Layout.preferredWidth: Tokens.destination
                model: root.preparation.drives.map(drive => Words.drive(drive)).concat(Words.otherFolder)
                displayText: currentIndex >= 0 ? currentText : other > 0 ? Words.choose : Words.noDrive
                Component.onCompleted: follow()
                onModelChanged: follow()
                onActivated: index => {
                    if (index === other)
                        output.open();
                    else
                        root.preparation.chooseDrive(index);
                    follow();
                }
            }
            Label {
                Layout.fillWidth: true
                text: root.tooBig ? Words.tooBig : ""
                elide: Text.ElideRight
            }
            ActionButton {
                text: Words.prepare(root.preparation.chosen, root.preparation.size)
                glyph: "prepare"
                highlighted: true
                enabled: root.drive !== null && root.preparation.chosen > 0 && !root.tooBig && !root.preparation.looking
                onClicked: root.preparation.prepare()
            }
        }
    }
    FolderDialog {
        id: output

        title: Words.otherFolder
        onAccepted: root.preparation.chooseFolder(selectedFolder)
    }
    FileDialog {
        id: coverDialog

        title: Words.chooseCover
        nameFilters: [Words.pictureFiles + " (*.png *.jpg *.jpeg)"]
        onAccepted: root.preparation.cover(root.asked, selectedFile)
    }
    FileDialog {
        id: patchDialog

        title: Words.addTranslation
        nameFilters: [Words.patches + " (*.ips *.bps *.ups *.xdelta *.vcdiff)"]
        onAccepted: root.preparation.patch(root.asked, selectedFile)
    }
    FileDialog {
        id: filesDialog

        title: Words.addFiles
        fileMode: FileDialog.OpenFiles
        onAccepted: root.preparation.join(root.asked, selectedFiles)
    }
    MissingDialog {
        preparation: root.preparation
    }
    TitleDialog {
        id: titleDialog

        onRenamed: title => root.preparation.rename(root.asked, title)
    }
}

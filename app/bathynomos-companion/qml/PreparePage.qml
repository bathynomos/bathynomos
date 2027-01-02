import QtQuick
import QtQuick.Dialogs
import BathynomOS.Companion

// Games become what the console reads: the player adds them, checks them, and has them
// written.
Item {
    id: root

    readonly property bool working: games.stage === Preparation.Working

    Component.onCompleted: games.addNamed()

    // Files dropped anywhere on the page are added.
    DropArea {
        id: drop

        anchors.fill: parent
        enabled: !root.working
        onEntered: drag => drag.accepted = drag.hasUrls
        onDropped: event => games.add(event.urls)
    }
    Preparation {
        id: games
    }
    Timer {
        interval: Tokens.drivesEvery
        running: games.stage === Preparation.Listed
        repeat: true
        triggeredOnStart: true
        onTriggered: games.refreshDrives()
    }
    FolderDialog {
        id: folder

        title: Words.chooseFolder
        onAccepted: games.add([selectedFolder])
    }
    FileDialog {
        id: files

        title: Words.chooseFiles
        fileMode: FileDialog.OpenFiles
        onAccepted: games.add(selectedFiles)
    }
    EmptyView {
        anchors.fill: parent
        visible: games.stage === Preparation.Empty
        looking: games.looking
        problems: games.problems
        dropping: drop.containsDrag
        onStopped: games.stop()
        onFolderAsked: folder.open()
        onFilesAsked: files.open()
    }
    GamesView {
        id: list

        anchors.fill: parent
        visible: games.stage === Preparation.Listed && !coverPage.visible
        preparation: games
        onFolderAsked: folder.open()
        onFilesAsked: files.open()
        onCoversAsked: (game, title, titleAbroad) => coverPage.show(game, title, titleAbroad)
    }
    CoverPage {
        id: coverPage

        anchors.fill: parent
        onChosen: (game, picture) => games.cover(game, picture)
        onClosed: list.takeFocus()
        onPictureAsked: {
            close();
            list.chooseCover(game);
        }
    }
    WorkView {
        anchors.fill: parent
        visible: root.working
        preparation: games
    }
    EndView {
        anchors.fill: parent
        visible: games.stage === Preparation.Ended
        preparation: games
    }
}

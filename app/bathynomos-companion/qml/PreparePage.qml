import QtQuick
import QtQuick.Dialogs
import BathynomOS.Companion

// Games become what the console reads: the player adds them, checks them, and has them
// written.
Item {
    id: root

    required property var places

    Component.onCompleted: preparation.add(places)

    // Files dropped anywhere on the page are added.
    DropArea {
        id: drop

        anchors.fill: parent
        enabled: preparation.stage !== Preparation.Working
        onEntered: drag => drag.accepted = drag.hasUrls
        onDropped: event => preparation.add(event.urls)
    }
    Preparation {
        id: preparation
    }
    Timer {
        interval: Tokens.drivesEvery
        running: preparation.stage === Preparation.Listed
        repeat: true
        triggeredOnStart: true
        onTriggered: preparation.refreshDrives()
    }
    FolderDialog {
        id: folder

        title: Words.chooseFolder
        onAccepted: preparation.add([selectedFolder])
    }
    FileDialog {
        id: files

        title: Words.chooseFiles
        fileMode: FileDialog.OpenFiles
        onAccepted: preparation.add(selectedFiles)
    }
    EmptyView {
        anchors.fill: parent
        visible: preparation.stage === Preparation.Empty
        looking: preparation.looking
        problems: preparation.problems
        dropping: drop.containsDrag
        onFolderAsked: folder.open()
        onFilesAsked: files.open()
    }
    GamesView {
        anchors.fill: parent
        visible: preparation.stage === Preparation.Listed
        preparation: preparation
        onFolderAsked: folder.open()
        onFilesAsked: files.open()
    }
    WorkView {
        anchors.fill: parent
        visible: preparation.stage === Preparation.Working
        preparation: preparation
    }
    EndView {
        anchors.fill: parent
        visible: preparation.stage === Preparation.Ended
        preparation: preparation
    }
}

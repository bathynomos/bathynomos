import QtQuick
import Hearth.Design
import Hearth.Shell

// How to prepare a USB drive on a computer. The only screen that names file
// types.
StageTemplate {
    id: root

    title: qsTr("Prepare a USB drive")
    //: %1 is a list of file name extensions: ".sfc, .md".
    body: qsTr("Hearth takes .hearth packages, whole folders or installers of Windows games, and game files: %1. To show a cover, put a PNG or JPEG image with the same name next to a game.").arg(root.shell.gameExtensions)

    NumberedSteps {
        anchors.verticalCenter: parent.verticalCenter
        width: parent.width
        metrics: root.metrics
        steps: [qsTr("On a computer, format the drive as exFAT or FAT32."), qsTr("Copy your games anywhere on the drive."), qsTr("Plug the drive into the console.")]
    }
}

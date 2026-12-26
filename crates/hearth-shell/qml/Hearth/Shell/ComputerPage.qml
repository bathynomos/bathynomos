import QtQuick
import Hearth.Design
import Hearth.Shell

// A computer whose games are played here: which of them, and forgetting it.
StageTemplate {
    id: root

    // Whether the focused row is drawn focused.
    required property bool showsFocus

    readonly property int blocker: shell.computerBlocker
    readonly property var hints: [
        {
            button: HintBar.Back,
            label: qsTr("Back")
        },
        {
            button: HintBar.Accept,
            label: qsTr("Choose")
        }
    ]

    title: shell.computerName
    titleLines: 3
    body: shell.computerGames === 0 ? qsTr("None of its games is on the console yet.") : qsTr("%Ln of its games are on the console.", "", shell.computerGames)

    Column {
        anchors.verticalCenter: parent.verticalCenter
        width: parent.width

        MenuRow {
            width: parent.width
            metrics: root.metrics
            text: qsTr("Choose games")
            opensPage: true
            focused: root.showsFocus && root.shell.computersFocus === 0
        }

        MenuRow {
            width: parent.width
            metrics: root.metrics
            text: qsTr("Forget this computer")
            value: root.blocker < 0 ? "" : (root.shell.computerBlockerCloses ? Strings.gameClosing : Strings.closeFirst).arg(root.shell.titleName(root.blocker))
            cycles: false
            held: root.blocker >= 0
            focused: root.showsFocus && root.shell.computersFocus === 1
        }
    }
}

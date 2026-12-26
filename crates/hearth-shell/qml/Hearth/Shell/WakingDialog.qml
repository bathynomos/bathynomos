import QtQuick
import Hearth.Design
import Hearth.Shell

// Waits for the computer that runs a game to wake up.
DialogTemplate {
    id: root

    shown: shell.homeDialog === Shell.WakingComputerDialog
    hints: [
        {
            button: HintBar.Back,
            label: Strings.cancel
        }
    ]

    UiText {
        width: parent.width
        metrics: root.metrics
        textStyle: UiText.Title
        wrapMode: Text.Wrap
        //: %1 is the name of a computer that sleeps, whose game the player starts.
        text: qsTr("Waking %1").arg(root.shell.startComputer)
    }

    Spinner {
        anchors.horizontalCenter: parent.horizontalCenter
        metrics: root.metrics
    }

    DialogButtons {
        width: parent.width
        metrics: root.metrics
        labels: [Strings.cancel]
        focusIndex: root.active ? 0 : -1
    }
}

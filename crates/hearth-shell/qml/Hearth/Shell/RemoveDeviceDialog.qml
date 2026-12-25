import QtQuick
import Hearth.Design
import Hearth.Shell

// Confirms the removal of one of "My devices".
QuestionDialog {
    id: root

    shown: shell.homeDialog === Shell.RemoveDeviceDialog
    focusIndex: shell.homeDialogFocus
    //: Takes a device off the list of those added.
    confirmation: qsTr("Remove")

    UiText {
        width: parent.width
        metrics: root.metrics
        textStyle: UiText.Title
        wrapMode: Text.Wrap
        //: %1 is the name of a phone, a tablet or a computer.
        text: qsTr("Remove %1?").arg(Strings.myDevice(root.shell.openedDevice))
    }

    UiText {
        width: parent.width
        metrics: root.metrics
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        text: qsTr("It will need a new code to be used again.")
    }
}

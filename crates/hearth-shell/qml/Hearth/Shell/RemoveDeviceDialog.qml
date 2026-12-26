import QtQuick
import Hearth.Design
import Hearth.Shell

// Confirms that a device of the player, or the console of a friend, is removed.
QuestionDialog {
    id: root

    readonly property var device: shell.homeDevice

    shown: shell.homeDialog === Shell.RemoveDeviceDialog
    focusIndex: shell.homeDialogFocus
    confirmation: qsTr("Remove")

    UiText {
        width: parent.width
        metrics: root.metrics
        textStyle: UiText.Title
        wrapMode: Text.Wrap
        //: %1 is the name of a device.
        text: qsTr("Remove %1?").arg(root.device.name)
    }

    UiText {
        width: parent.width
        metrics: root.metrics
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        text: {
            if (root.device.friend)
                return qsTr("It can no longer send games to this console, or ask for them.");
            return qsTr("It receives no more saves or games, and keeps those it has. Its apps stay signed in: to end that, change the passwords of your accounts.");
        }
    }

    UiText {
        visible: !root.device.friend
        width: parent.width
        metrics: root.metrics
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        text: qsTr("Your devices that are off now go on accepting it until they are on again.")
    }
}

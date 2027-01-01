import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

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
        textStyle: root.metrics.narrow ? UiText.Label : UiText.Body
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        text: {
            if (root.device.friend)
                return qsTr("It can no longer send games to this console, or ask for them.");
            return qsTr("It receives nothing more, and keeps what it has. Your devices that are off refuse it once they are on again. To sign its apps out, change your passwords.");
        }
    }
}

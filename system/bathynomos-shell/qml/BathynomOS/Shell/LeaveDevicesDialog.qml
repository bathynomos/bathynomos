import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// Confirms that this console shares with no other device any more.
QuestionDialog {
    id: root

    shown: shell.homeDialog === Shell.LeaveDevicesDialog
    focusIndex: shell.homeDialogFocus
    confirmation: Strings.stopSharing

    UiText {
        width: parent.width
        metrics: root.metrics
        textStyle: UiText.Title
        wrapMode: Text.Wrap
        text: qsTr("Stop sharing with your other devices?")
    }

    UiText {
        width: parent.width
        metrics: root.metrics
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        text: qsTr("This console keeps its games and saves. To share again, it has to be added again.")
    }
}

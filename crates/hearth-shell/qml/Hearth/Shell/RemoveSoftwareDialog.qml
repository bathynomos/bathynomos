import QtQuick
import Hearth.Design
import Hearth.Shell

// Removing the system software of a console, over Settings.
QuestionDialog {
    id: root

    shown: shell.homeDialog === Shell.RemoveSoftwareDialog
    focusIndex: shell.homeDialogFocus
    //: A button: removes the system software from the console.
    confirmation: qsTr("Remove")

    UiText {
        width: parent.width
        metrics: root.metrics
        textStyle: UiText.Title
        wrapMode: Text.Wrap
        text: Strings.removesSoftware(root.shell.askedSoftware)
    }

    UiText {
        width: parent.width
        metrics: root.metrics
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        text: qsTr("Its games stay, but won't start until you import it again.")
    }
}

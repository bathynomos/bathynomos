import QtQuick
import Hearth.Design
import Hearth.Shell

// Forgetting a computer whose games are played here, over its page.
QuestionDialog {
    id: root

    shown: shell.homeDialog === Shell.ForgetComputerDialog
    focusIndex: shell.homeDialogFocus
    //: Makes the console forget a computer.
    confirmation: qsTr("Forget")

    DialogHeader {
        width: parent.width
        metrics: root.metrics
        //: %1 is the name of a computer.
        title: qsTr("Forget %1?").arg(root.shell.computerName)
    }

    UiText {
        width: parent.width
        metrics: root.metrics
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        text: qsTr("Its games will be removed from this console. They stay on the computer, with their saves.")
    }
}

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// Erasing the activity of a profile, over its page.
QuestionDialog {
    id: root

    shown: shell.homeDialog === Shell.EraseActivityDialog
    focusIndex: shell.homeDialogFocus
    //: A button: erases the activity of a profile.
    confirmation: qsTr("Erase")

    DialogHeader {
        width: parent.width
        metrics: root.metrics
        //: %1 is the name of a profile.
        title: qsTr("Erase %1's history?").arg(Strings.profileName(root.shell.chosenProfile))
    }
}

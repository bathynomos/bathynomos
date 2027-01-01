import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// Confirms what the installation erases.
QuestionDialog {
    id: root

    // The model and the size of the disk.
    required property string disk

    shown: shell.homeDialog === Shell.InstallDialog
    focusIndex: shell.homeDialogFocus
    confirmation: qsTr("Erase and install")

    UiText {
        width: parent.width
        metrics: root.metrics
        textStyle: UiText.Title
        wrapMode: Text.Wrap
        //: %1 is an internal drive of the console: its name and its size.
        text: qsTr("Erase %1?").arg(root.disk)
    }

    UiText {
        width: parent.width
        metrics: root.metrics
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        text: qsTr("Everything on it will be erased. This can't be undone.")
    }
}

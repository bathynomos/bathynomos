import QtQuick
import Hearth.Design
import Hearth.Shell

// Removing a store, over its options.
QuestionDialog {
    id: root

    shown: shell.homeDialog === Shell.RemoveStoreDialog
    focusIndex: shell.homeDialogFocus
    confirmation: qsTr("Remove")

    UiText {
        width: parent.width
        metrics: root.metrics
        textStyle: UiText.Title
        wrapMode: Text.Wrap
        maximumLineCount: 3
        elide: Text.ElideRight
        //: %1 is the name of a store, such as "GOG".
        text: qsTr("Remove %1?").arg(root.shell.storeOptionsName)
    }

    UiText {
        width: parent.width
        metrics: root.metrics
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        //: What becomes of the games of a store that is being removed.
        text: qsTr("Its games stay on the console, without updates. Those still being downloaded won't be added.")
    }
}

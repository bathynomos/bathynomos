import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// Removing a transfer that has received something, over its options.
QuestionDialog {
    id: root

    readonly property bool moves: shell.optionTransfer.moves ?? false

    shown: shell.homeDialog === Shell.RemoveTransferDialog
    focusIndex: shell.homeDialogFocus
    confirmation: moves ? qsTr("Stop") : qsTr("Remove")

    UiText {
        width: parent.width
        metrics: root.metrics
        textStyle: UiText.Title
        wrapMode: Text.Wrap
        text: {
            const title = root.shell.optionTransfer.title ?? "";
            if (root.moves)
                //: %1 is the title of a game or an app that goes to another drive.
                return qsTr("Stop moving %1?").arg(title);
            //: %1 is the title of a game or an app being downloaded.
            return qsTr("Stop adding %1?").arg(title);
        }
    }

    UiText {
        width: parent.width
        metrics: root.metrics
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        text: root.moves ? qsTr("It stays where it is.") : qsTr("What was already copied is deleted.")
    }
}

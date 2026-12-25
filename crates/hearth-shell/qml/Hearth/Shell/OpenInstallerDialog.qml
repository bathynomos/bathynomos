import QtQuick
import Hearth.Design
import Hearth.Shell

// Installing a game again, whose questions the player answers with a pointer, over the
// options of its transfer.
QuestionDialog {
    id: root

    shown: shell.homeDialog === Shell.OpenInstallerDialog
    focusIndex: shell.homeDialogFocus
    confirmation: qsTr("Install")

    DialogHeader {
        width: parent.width
        metrics: root.metrics
        //: %1 is the title of a game.
        title: qsTr("Install %1?").arg(root.shell.optionTransfer.title ?? "")
    }

    UiText {
        width: parent.width
        metrics: root.metrics
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        text: qsTr("It starts again from the beginning. Keep the USB drive connected. The left stick moves a pointer, and the menu, when you hold HOME, has a keyboard.")
    }

    PointerButtons {
        width: parent.width
        metrics: root.metrics
        shell: root.shell
    }

    ClosesFirst {
        width: parent.width
        metrics: root.metrics
        shell: root.shell
    }
}

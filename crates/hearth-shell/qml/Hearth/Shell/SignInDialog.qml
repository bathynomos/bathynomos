import QtQuick
import Hearth.Design
import Hearth.Shell

// Opening the page of the web on which the player signs in to a store, with a pointer, over
// the page of the store.
QuestionDialog {
    id: root

    shown: shell.homeDialog === Shell.SignInDialog
    focusIndex: shell.homeDialogFocus
    confirmation: Strings.signIn

    DialogHeader {
        width: parent.width
        metrics: root.metrics
        //: %1 is the name of a store, such as "GOG".
        title: qsTr("Sign in to %1?").arg(root.shell.store.name)
    }

    UiText {
        width: parent.width
        metrics: root.metrics
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        //: %1 is the name of a store, such as "GOG".
        text: qsTr("The page of %1 opens. The left stick moves a pointer, and the keyboard opens when you choose a field.").arg(root.shell.store.name)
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

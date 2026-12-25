import QtQuick
import Hearth.Design
import Hearth.Shell

// Removing a catalogue, over its page.
QuestionDialog {
    id: root

    shown: shell.homeDialog === Shell.RemoveCatalogueDialog
    focusIndex: shell.homeDialogFocus
    confirmation: qsTr("Remove")

    UiText {
        width: parent.width
        metrics: root.metrics
        textStyle: UiText.Title
        wrapMode: Text.Wrap
        maximumLineCount: 3
        elide: Text.ElideRight
        //: %1 is the name of a catalogue of games and apps, or its address.
        text: qsTr("Remove “%1”?").arg(root.shell.catalogue.name)
    }

    UiText {
        width: parent.width
        metrics: root.metrics
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        text: {
            const stays = qsTr("What you installed from it stays on the console, without updates.");
            //: What is in the list of transfers from the catalogue that is being removed.
            return root.shell.catalogue.brought ? `${stays} ${qsTr("What is still being added from it won't be.")}` : stays;
        }
    }
}

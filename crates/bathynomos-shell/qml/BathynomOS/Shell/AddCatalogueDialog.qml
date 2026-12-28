import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// Adding the catalogue that was found at an address: the one warning about what
// catalogues offer.
QuestionDialog {
    id: root

    readonly property var catalogue: shell.addedCatalogue

    shown: shell.homeDialog === Shell.AddCatalogueDialog
    focusIndex: shell.homeDialogFocus
    //: A button: adds a catalogue of games and apps.
    confirmation: qsTr("Add")
    // The whole address shows, whatever its length.
    spacing: root.metrics.narrow ? root.metrics.space3 : root.metrics.space5

    DialogHeader {
        width: parent.width
        metrics: root.metrics
        title: qsTr("Add this catalogue?")
        // Unknown until the console has a network.
        subtitle: root.catalogue.name
    }

    UiText {
        width: parent.width
        metrics: root.metrics
        textStyle: UiText.Caption
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        text: {
            if (root.catalogue.server !== "")
                //: %1 is the address of a catalogue, such as "example.org/games", and %2 the name of a server, such as "example.net".
                return qsTr("%1, which leads to %2").arg(root.catalogue.address).arg(root.catalogue.server);
            return root.catalogue.address;
        }
    }

    UiText {
        width: parent.width
        metrics: root.metrics
        textStyle: root.metrics.narrow ? UiText.Label : UiText.Body
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        text: qsTr("BathynomOS doesn't check what it offers, but keeps it apart from the rest of the console.")
    }
}

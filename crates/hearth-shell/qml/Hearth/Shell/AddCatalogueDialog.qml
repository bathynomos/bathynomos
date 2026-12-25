import QtQuick
import Hearth.Design
import Hearth.Shell

// Adding the catalogue that was found at an address: the one warning about what
// catalogues offer.
QuestionDialog {
    id: root

    readonly property var catalogue: shell.addedCatalogue

    shown: shell.homeDialog === Shell.AddCatalogueDialog
    focusIndex: shell.homeDialogFocus
    //: A button: adds a catalogue of games and apps.
    confirmation: qsTr("Add")

    UiText {
        width: parent.width
        metrics: root.metrics
        textStyle: UiText.Title
        wrapMode: Text.Wrap
        text: {
            if (root.catalogue.name === "")
                return qsTr("Add this catalogue?");
            //: %1 is the name of a catalogue of games and apps.
            return qsTr("Add “%1”?").arg(root.catalogue.name);
        }
    }

    UiText {
        width: parent.width
        metrics: root.metrics
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        text: {
            if (root.catalogue.name === "")
                //: %1 is the address of a catalogue, such as "example.org/games".
                return qsTr("From %1. Its name and what it offers show once the console is connected to a network.").arg(root.catalogue.address);
            if (root.catalogue.server !== "")
                //: %1 is the address of a catalogue, such as "example.org/games", and %2 the name of a server, such as "example.net".
                return qsTr("From %1, which leads to %2.").arg(root.catalogue.address).arg(root.catalogue.server);
            //: %1 is the address of a catalogue, such as "example.org/games".
            return qsTr("From %1.").arg(root.catalogue.address);
        }
    }

    UiText {
        width: parent.width
        metrics: root.metrics
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        text: {
            const unchecked = qsTr("Hearth doesn't check what this catalogue offers: whoever publishes it answers for it. What you install from it is kept apart from the rest of the console.");
            return root.shell.lookForUpdates ? `${unchecked} ${qsTr("The console will look there for updates.")}` : unchecked;
        }
    }
}

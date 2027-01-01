import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// Tells why no catalogue was found at an address, and offers to correct it.
DialogTemplate {
    id: root

    readonly property var catalogue: shell.addedCatalogue
    readonly property string reason: {
        switch (catalogue.failure) {
        case Shell.CatalogueNotAnswering:
            return Strings.catalogueSilent(catalogue.address);
        case Shell.CatalogueNotBrought:
            return Strings.catalogueNotDownloaded(catalogue.address);
        case Shell.ConsoleNotConnected:
            return qsTr("The console isn't connected to a network.");
        default:
            //: %1 is what the player typed as an address, such as "example.org/games".
            return qsTr("Nothing at %1 is a catalogue. Check the address.").arg(catalogue.address);
        }
    }

    shown: shell.homeDialog === Shell.NoCatalogueDialog
    hints: {
        const cancel = {
            button: HintBar.Back,
            label: Strings.cancel
        };
        // A on Cancel reads the same as B.
        return shell.homeDialogFocus === 1 ? [cancel] : [cancel,
            {
                button: HintBar.Accept,
                label: qsTr("Try again")
            }
        ];
    }

    Column {
        width: parent.width
        spacing: root.metrics.space3

        UiText {
            width: parent.width
            metrics: root.metrics
            textStyle: UiText.Title
            wrapMode: Text.Wrap
            text: qsTr("No catalogue found")
        }

        UiText {
            width: parent.width
            metrics: root.metrics
            color: Tokens.textSecondary
            wrapMode: Text.Wrap
            text: root.reason
        }
    }

    DialogButtons {
        width: parent.width
        metrics: root.metrics
        labels: [qsTr("Try again"), Strings.cancel]
        focusIndex: root.active ? root.shell.homeDialogFocus : -1
    }
}

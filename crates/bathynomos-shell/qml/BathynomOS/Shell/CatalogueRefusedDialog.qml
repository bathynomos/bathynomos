import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// Tells why a catalogue that was found cannot be added.
DialogTemplate {
    id: root

    shown: shell.homeDialog === Shell.CatalogueRefusedDialog
    hints: [
        {
            button: HintBar.Back,
            label: Strings.cancel
        }
    ]

    Column {
        width: parent.width
        spacing: root.metrics.space3

        UiText {
            width: parent.width
            metrics: root.metrics
            textStyle: UiText.Title
            wrapMode: Text.Wrap
            text: qsTr("This catalogue can't be added")
        }

        UiText {
            width: parent.width
            metrics: root.metrics
            color: Tokens.textSecondary
            wrapMode: Text.Wrap
            text: root.shell.addedCatalogue.failure === Shell.CatalogueForNewerBathynomos ? qsTr("It needs a newer BathynomOS.") : qsTr("It passes itself off as BathynomOS's.")
        }
    }

    DialogButtons {
        width: parent.width
        metrics: root.metrics
        labels: [Strings.cancel]
        focusIndex: root.active ? 0 : -1
    }
}

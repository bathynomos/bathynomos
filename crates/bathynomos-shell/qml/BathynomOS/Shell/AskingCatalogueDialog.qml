import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// Waits for the server of the address that the player typed.
DialogTemplate {
    id: root

    shown: shell.homeDialog === Shell.AskingCatalogueDialog
    hints: [
        {
            button: HintBar.Back,
            label: Strings.cancel
        }
    ]

    UiText {
        width: parent.width
        metrics: root.metrics
        textStyle: UiText.Title
        wrapMode: Text.Wrap
        text: qsTr("Looking for the catalogue")
    }

    Spinner {
        anchors.horizontalCenter: parent.horizontalCenter
        metrics: root.metrics
    }

    DialogButtons {
        width: parent.width
        metrics: root.metrics
        labels: [Strings.cancel]
        focusIndex: root.active ? 0 : -1
    }
}

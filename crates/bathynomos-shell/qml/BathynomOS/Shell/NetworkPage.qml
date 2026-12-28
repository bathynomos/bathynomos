import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// The page of a network that the console knows.
Item {
    id: root

    required property Metrics metrics
    // One of the shell's `networks`.
    required property var network
    // The place of the focused row; -1 for none.
    required property int focusIndex
    readonly property bool connected: network?.standing === Shell.ConnectedNetwork
    readonly property bool silent: network?.standing === Shell.SilentNetwork

    UiText {
        x: root.metrics.rowPadding
        width: parent.width - 2 * x
        metrics: root.metrics
        textStyle: UiText.Heading
        elide: Text.ElideRight
        text: root.network?.name ?? ""
    }

    Column {
        y: root.metrics.headingLine + root.metrics.space4
        width: parent.width

        MenuRow {
            width: parent.width
            metrics: root.metrics
            text: root.connected ? qsTr("Disconnect") : qsTr("Connect")
            focused: root.focusIndex === 0
        }

        MenuRow {
            width: parent.width
            metrics: root.metrics
            text: qsTr("Forget this network")
            focused: root.focusIndex === 1
        }
    }

    UiText {
        x: root.metrics.rowPadding
        anchors.bottom: parent.bottom
        width: Math.min(root.metrics.readingWidth, parent.width - 2 * x)
        metrics: root.metrics
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        visible: root.focusIndex === 0 && (root.connected || root.silent)
        text: root.silent ? qsTr("The connection doesn't hold. Restarting the router may help.") : qsTr("The console stays off this network until you connect again.")
    }
}

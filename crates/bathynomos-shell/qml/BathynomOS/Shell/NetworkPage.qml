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
    // Whether it is drawn focused.
    required property bool showsFocus
    readonly property bool connected: network?.standing === Shell.ConnectedNetwork
    readonly property bool silent: network?.standing === Shell.SilentNetwork
    readonly property string focusName: focusIndex === 1 ? forget.text : connection.text
    readonly property string focusText: {
        if (focusIndex !== 0)
            return "";
        if (silent)
            return qsTr("The connection doesn't hold. Restarting the router may help.");
        return connected ? qsTr("The console stays off this network until you connect again.") : "";
    }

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
            id: connection

            width: parent.width
            metrics: root.metrics
            text: root.connected ? qsTr("Disconnect") : qsTr("Connect")
            focused: root.showsFocus && root.focusIndex === 0
        }

        MenuRow {
            id: forget

            width: parent.width
            metrics: root.metrics
            text: qsTr("Forget this network")
            focused: root.showsFocus && root.focusIndex === 1
        }
    }
}

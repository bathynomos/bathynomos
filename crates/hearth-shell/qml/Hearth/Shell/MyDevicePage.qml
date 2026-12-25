import QtQuick
import Hearth.Design
import Hearth.Shell

// The page of one of "My devices".
Item {
    id: root

    required property Metrics metrics
    // The shell's `openedDevice`.
    required property var device
    // The place of the focused row; -1 for none.
    required property int focusIndex
    // Whether it is drawn focused.
    required property bool showsFocus
    readonly property string focusName: focusIndex === 1 ? remove.text : Strings.myDevice(device)
    readonly property string focusText: focusIndex === 0 ? Strings.lastSeen(device) : ""

    UiText {
        x: root.metrics.rowPadding
        width: parent.width - 2 * x
        metrics: root.metrics
        textStyle: UiText.Heading
        elide: Text.ElideRight
        text: Strings.myDevice(root.device)
    }

    Column {
        y: root.metrics.headingLine + root.metrics.space4
        width: parent.width

        MenuRow {
            width: parent.width
            metrics: root.metrics
            //: What a device is called.
            text: qsTr("Name")
            value: Strings.myDevice(root.device)
            opensPage: true
            focused: root.showsFocus && root.focusIndex === 0
        }

        MenuRow {
            id: remove

            width: parent.width
            metrics: root.metrics
            text: qsTr("Remove this device")
            focused: root.showsFocus && root.focusIndex === 1
        }
    }
}

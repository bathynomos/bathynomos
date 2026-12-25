pragma ComponentBehavior: Bound

import QtQuick
import Hearth.Design
import Hearth.Shell

// "My devices": whether they show the second screen of games, what adds one,
// then each of them.
Item {
    id: root

    required property ShellController shell
    required property Metrics metrics
    // The place of the focused row; -1 for none.
    required property int focusIndex
    // Whether it is drawn focused.
    required property bool showsFocus
    readonly property string secondScreen: qsTr("Second screen")
    readonly property string addBlocker: {
        switch (shell.addBlocker) {
        case Shell.SecondScreenOff:
            return Strings.secondScreenNeeded;
        case Shell.NoNetwork:
            return Strings.networkNeeded;
        default:
            return "";
        }
    }
    readonly property var device: shell.myDevices[focusIndex - 2] ?? null
    readonly property string focusName: {
        switch (focusIndex) {
        case 0:
            return secondScreen;
        case 1:
            return Strings.addDevice;
        default:
            return Strings.myDevice(device);
        }
    }
    readonly property string focusText: {
        switch (focusIndex) {
        case 0:
            return qsTr("A phone, a tablet or a computer shows one of the screens of a game that has two, and takes its touch.");
        case 1:
            return qsTr("Shows a code to scan with the device.");
        default:
            return "";
        }
    }
    // What A does.
    readonly property string focusHint: focusIndex === 0 ? Strings.switches(shell.secondScreenOn) : qsTr("Choose")

    UiText {
        id: title

        x: root.metrics.rowPadding
        width: parent.width - 2 * x
        metrics: root.metrics
        textStyle: UiText.Heading
        elide: Text.ElideRight
        text: Strings.myDevices
    }

    RowList {
        id: rows

        y: root.metrics.headingLine + root.metrics.space4
        width: parent.width
        height: parent.height - y
        metrics: root.metrics
        focusIndex: root.focusIndex

        MenuRow {
            y: rows.places[0]?.top ?? 0
            width: rows.width
            metrics: root.metrics
            text: root.secondScreen
            toggles: true
            on: root.shell.secondScreenOn
            focused: root.showsFocus && root.focusIndex === 0
        }

        MenuRow {
            y: rows.places[1]?.top ?? 0
            width: rows.width
            metrics: root.metrics
            text: Strings.addDevice
            value: root.addBlocker
            held: value !== ""
            opensPage: true
            focused: root.showsFocus && root.focusIndex === 1
        }

        Repeater {
            model: root.shell.myDevices

            delegate: MenuRow {
                id: row

                required property int index
                required property var modelData
                readonly property bool headed: index === 0

                gapAbove: headed ? root.metrics.space4 : 0
                headerHeight: headed ? root.metrics.captionLine + root.metrics.space2 : 0
                y: rows.places[index + 2]?.top ?? 0
                width: rows.width
                metrics: root.metrics
                icon: Strings.browserIcon(modelData)
                text: Strings.myDevice(modelData)
                textElide: Text.ElideRight
                value: Strings.lastSeen(modelData)
                opensPage: true
                focused: root.showsFocus && root.focusIndex === index + 2

                UiText {
                    visible: row.headed
                    x: root.metrics.rowPadding
                    y: -row.headerHeight
                    metrics: root.metrics
                    textStyle: UiText.Caption
                    color: Tokens.textTertiary
                    //: The header of the phones, tablets and computers added.
                    text: qsTr("Added devices")
                }
            }
        }
    }
}

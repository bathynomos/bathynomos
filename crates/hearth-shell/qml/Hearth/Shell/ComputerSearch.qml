pragma ComponentBehavior: Bound

import QtQuick
import Hearth.Design
import Hearth.Shell

// The computers that answer on the network, then what to do when the one looked
// for is not there.
StageTemplate {
    id: root

    // Whether the focused row is drawn focused.
    required property bool showsFocus

    readonly property var computers: shell.foundComputers
    readonly property var hints: [
        {
            button: HintBar.Back,
            label: qsTr("Back")
        },
        {
            button: HintBar.Accept,
            label: qsTr("Choose")
        }
    ]

    title: qsTr("Add a computer")
    body: qsTr("Its games run there, and you play them here. The computer and the console need to be on the same network.")

    RowList {
        id: list

        anchors.verticalCenter: parent.verticalCenter
        width: parent.width
        height: Math.min(contentHeight, parent.height)
        metrics: root.metrics
        focusIndex: root.shell.computersFocus

        Repeater {
            // The computers found, then the help and the address.
            model: root.computers.length + 2

            delegate: MenuRow {
                id: row

                required property int index
                readonly property var computer: root.computers[index]
                readonly property bool first: index === 0 && computer !== undefined
                readonly property bool help: index === root.computers.length
                // What shows over the row.
                readonly property real headerHeight: (first ? found.height + root.metrics.space2 : 0) + (help ? status.height + root.metrics.space3 + root.metrics.space4 : 0)

                y: list.places[index]?.top ?? 0
                width: list.width
                metrics: root.metrics
                icon: computer ? "desktop-tower" : ""
                text: computer ? computer.name : help ? qsTr("How to prepare the computer") : qsTr("Type its address")
                textElide: Text.ElideRight
                //: Beside a computer of the network: it is already paired with the console.
                value: computer?.known ? qsTr("Known") : ""
                opensPage: true
                focused: root.showsFocus && index === root.shell.computersFocus

                UiText {
                    id: found

                    x: root.metrics.rowPadding
                    y: -row.headerHeight
                    visible: row.first
                    metrics: root.metrics
                    textStyle: UiText.Caption
                    color: Tokens.textTertiary
                    text: qsTr("Computers found")
                }

                WaitingLine {
                    id: status

                    x: root.metrics.rowPadding
                    y: -height - root.metrics.space4
                    visible: row.help
                    width: row.width - 2 * x
                    metrics: root.metrics
                    text: root.computers.length === 0 && root.shell.computersSearched ? qsTr("No computer found yet. Prepare it first, or type its address, which its network settings show.") : qsTr("Searching…")
                }
            }
        }
    }

    ScrollIndicator {
        anchors.left: list.right
        anchors.leftMargin: root.metrics.space4
        y: list.y
        height: list.height
        metrics: root.metrics
        total: list.contentHeight
        shown: list.height
        from: list.contentY
    }
}

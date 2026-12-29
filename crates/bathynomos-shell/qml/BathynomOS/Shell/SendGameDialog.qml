pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// The player sends a game to one of the other consoles, and says which.
DialogTemplate {
    id: root

    readonly property int game: shell.dialogTarget

    shown: shell.homeDialog === Shell.SendGameDialog
    spacing: metrics.narrow ? metrics.space3 : metrics.space5
    hints: [
        {
            button: HintBar.Back,
            label: Strings.cancel
        },
        {
            button: HintBar.Accept,
            //: Sends a game to the console chosen in a list.
            label: qsTr("Send")
        }
    ]

    DialogHeader {
        id: header

        width: parent.width
        metrics: root.metrics
        title: qsTr("Send to which console?")
        subtitle: root.game >= 0 ? root.shell.titleName(root.game) : ""

        GamePicture {
            width: root.metrics.dialogArt
            radius: root.metrics.radiusMedium
            metrics: root.metrics
            shell: root.shell
            game: root.game
        }
    }

    Item {
        readonly property real room: root.maxContentHeight - header.height - root.spacing
        readonly property real rowHeight: list.items[0]?.height ?? root.metrics.rowHeight

        width: parent.width
        height: Math.min(list.contentHeight, Math.floor(room / rowHeight) * rowHeight)

        RowList {
            id: list

            anchors.fill: parent
            metrics: root.metrics
            focusIndex: root.shell.homeDialogFocus

            Repeater {
                model: root.shell.receivers

                delegate: ChoiceRow {
                    required property int index
                    required property var modelData

                    y: list.places[index]?.top ?? 0
                    width: list.width
                    metrics: root.metrics
                    text: modelData.name
                    detail: modelData.seen === 0 ? qsTr("On now") : modelData.seen > 0 ? qsTr("Last seen: %1").arg(Strings.moment(modelData.seen)) : Strings.seen(modelData)
                    focused: index === root.shell.homeDialogFocus && root.active
                }
            }
        }

        ScrollIndicator {
            anchors.left: parent.right
            anchors.leftMargin: root.metrics.space3
            height: parent.height
            metrics: root.metrics
            total: list.contentHeight
            shown: list.height
            from: list.scroll
        }
    }
}

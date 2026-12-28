pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// A game that went on on several consoles since its saves were last the same: the player says
// which one to go on with, before it starts.
DialogTemplate {
    id: root

    readonly property int game: shell.dialogTarget

    shown: shell.homeDialog === Shell.ChooseSaveDialog
    spacing: metrics.narrow ? metrics.space3 : metrics.space5
    hints: [
        {
            button: HintBar.Back,
            label: Strings.cancel
        },
        {
            button: HintBar.Accept,
            label: qsTr("Choose")
        }
    ]

    DialogHeader {
        id: header

        width: parent.width
        metrics: root.metrics
        title: qsTr("Which save do you want to continue?")
        subtitle: root.game >= 0 ? root.shell.titleName(root.game) : ""

        GamePicture {
            width: root.metrics.dialogArt
            radius: root.metrics.radiusMedium
            metrics: root.metrics
            shell: root.shell
            game: root.game
        }
    }

    UiText {
        id: explanation

        width: parent.width
        metrics: root.metrics
        textStyle: root.metrics.narrow ? UiText.Label : UiText.Body
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        //: Under "Which save do you want to continue?". "Earlier saves" is the name of a page of a game.
        text: qsTr("What you don't choose is kept in Earlier saves.")
    }

    Item {
        readonly property real room: root.maxContentHeight - header.height - explanation.height - 2 * root.spacing
        readonly property real rowHeight: list.items[0]?.height ?? root.metrics.rowHeight

        width: parent.width
        height: Math.min(list.contentHeight, Math.floor(room / rowHeight) * rowHeight)

        RowList {
            id: list

            anchors.fill: parent
            metrics: root.metrics
            focusIndex: root.shell.homeDialogFocus

            Repeater {
                model: root.shell.savesToChoose

                delegate: ChoiceRow {
                    required property int index
                    required property var modelData

                    y: list.places[index]?.top ?? 0
                    width: list.width
                    metrics: root.metrics
                    //: The save that this console holds, among those to choose from.
                    text: modelData.holder === "" ? qsTr("This console") : modelData.holder
                    value: Strings.saveFacts(modelData)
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

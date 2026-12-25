pragma ComponentBehavior: Bound

import QtQuick
import Hearth.Design
import Hearth.Shell

// A game whose saves went on in several places since they were last the same: the player says
// which one to go on with, before it starts.
DialogTemplate {
    id: root

    readonly property int game: shell.dialogTarget

    shown: shell.homeDialog === Shell.ChooseSaveDialog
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
        width: parent.width
        metrics: root.metrics
        title: qsTr("Which save do you want to use?")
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
        width: parent.width
        metrics: root.metrics
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        //: Under "Which save do you want to use?", above the saves of a game to choose from.
        text: qsTr("You played on this console and elsewhere. What you don't choose is kept for a while.")
    }

    RowList {
        id: list

        width: parent.width
        height: contentHeight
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
                text: modelData.store ?? qsTr("This console")
                //: In place of when a save was written.
                value: modelData.written === undefined ? qsTr("Date unknown") : Strings.moment(modelData.written)
                focused: index === root.shell.homeDialogFocus && root.active
            }
        }
    }
}

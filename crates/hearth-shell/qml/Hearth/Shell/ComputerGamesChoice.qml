pragma ComponentBehavior: Bound

import QtQuick
import Hearth.Design
import Hearth.Shell

// The games that a computer offers, each with a toggle, under the button that
// adds those chosen.
Item {
    id: root

    required property Metrics metrics
    required property ShellController shell
    required property bool showsFocus

    readonly property var games: shell.offeredGames
    readonly property int included: games.filter(game => game.included).length
    readonly property string confirmation: included > 0 ? qsTr("Add %Ln games", "", included) : qsTr("Add games")

    RowList {
        id: list

        anchors.verticalCenter: parent.verticalCenter
        width: parent.width
        height: Math.min(contentHeight, parent.height)
        metrics: root.metrics
        focusIndex: root.shell.computersFocus + 1

        Item {
            id: header

            width: list.width
            height: button.height + (reason.visible ? reason.height : 0) + root.metrics.space4 + section.height + root.metrics.space2

            PillButton {
                id: button

                minWidth: root.metrics.buttonStackWidth
                width: Math.min(implicitWidth, parent.width)
                metrics: root.metrics
                held: root.included === 0
                focused: root.showsFocus && root.shell.computersFocus < 0
                text: root.confirmation
            }

            UiText {
                id: reason

                anchors.top: button.bottom
                x: root.metrics.rowPadding
                visible: root.included === 0
                metrics: root.metrics
                textStyle: UiText.Label
                color: Tokens.textSecondary
                text: qsTr("No game is included")
            }

            UiText {
                id: section

                anchors.bottom: parent.bottom
                anchors.bottomMargin: root.metrics.space2
                x: root.metrics.rowPadding
                metrics: root.metrics
                textStyle: UiText.Caption
                color: Tokens.textTertiary
                text: qsTr("On the computer")
            }
        }

        Repeater {
            model: root.games.length

            delegate: MenuRow {
                id: row

                required property int index
                readonly property var game: root.games[index]

                y: list.places[index + 1]?.top ?? 0
                width: list.width
                metrics: root.metrics
                leadingWidth: root.metrics.rowArt
                text: game?.title ?? ""
                value: game?.added ? qsTr("Already on the console") : ""
                held: game?.added ?? false
                toggles: !held
                on: game?.included ?? false
                cycles: false
                focused: root.showsFocus && index === root.shell.computersFocus

                GameTile {
                    x: root.metrics.rowPadding
                    anchors.verticalCenter: parent.verticalCenter
                    width: root.metrics.rowArt
                    height: root.metrics.rowArt
                    radius: root.metrics.radiusSmall
                    metrics: root.metrics
                    name: row.text
                    cover: row.game?.cover ?? ""
                    coverSize: width
                    showsTitle: false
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

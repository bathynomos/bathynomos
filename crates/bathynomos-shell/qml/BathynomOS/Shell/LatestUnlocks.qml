pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// The last achievements that a player unlocked, the latest first.
Column {
    id: root

    required property ShellController shell
    required property Metrics metrics
    // As `ShellController.latestUnlocks` has them.
    required property var unlocks
    // Whether each says which game it is from.
    required property bool namesGames

    spacing: metrics.space4
    visible: unlocks.length > 0

    UiText {
        metrics: root.metrics
        textStyle: UiText.Caption
        color: Tokens.textTertiary
        //: The heading of the last achievements that a player unlocked.
        text: qsTr("Latest achievements")
    }

    Repeater {
        model: root.unlocks

        delegate: Item {
            id: unlock

            required property var modelData

            width: root.width
            height: Math.max(picture.height, words.height)

            AchievementPicture {
                id: picture

                anchors.verticalCenter: parent.verticalCenter
                width: root.metrics.rowArt
                height: width
                metrics: root.metrics
                picture: unlock.modelData.picture
                locked: false
            }

            Column {
                id: words

                anchors.left: picture.right
                anchors.leftMargin: root.metrics.iconGap
                anchors.right: day.left
                anchors.rightMargin: root.metrics.space3
                anchors.verticalCenter: parent.verticalCenter

                UiText {
                    width: parent.width
                    metrics: root.metrics
                    textStyle: UiText.Label
                    elide: Text.ElideRight
                    text: unlock.modelData.title
                }

                UiText {
                    width: parent.width
                    visible: root.namesGames
                    metrics: root.metrics
                    textStyle: UiText.Caption
                    color: Tokens.textSecondary
                    elide: Text.ElideRight
                    text: root.shell.titleName(unlock.modelData.game)
                }
            }

            UiText {
                id: day

                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                metrics: root.metrics
                textStyle: UiText.Label
                color: Tokens.textSecondary
                text: Strings.unlockDay(unlock.modelData)
            }
        }
    }
}

import QtQuick
import Hearth.Design
import Hearth.Shell

// An entry of the list of transfers: its cover, its title, its size, where it
// comes from, how much of it is done and the time left.
RowFrame {
    id: root

    // As `ShellController.transfers` has it.
    required property var transfer

    leadingWidth: metrics.rowArt
    textHeight: metrics.bodyLine + 2 * metrics.captionLine

    GameTile {
        x: root.metrics.rowPadding
        anchors.verticalCenter: parent.verticalCenter
        width: root.metrics.rowArt
        height: root.metrics.rowArt
        radius: root.metrics.radiusSmall
        metrics: root.metrics
        name: title.text
        icon: root.transfer.games === 0 ? "gear-six" : ""
        cover: root.transfer.cover
        coverSize: width
        showsTitle: false
    }

    Item {
        anchors.verticalCenter: parent.verticalCenter
        x: root.contentX
        width: root.width - x - root.metrics.rowPadding
        height: root.textHeight

        UiText {
            id: title

            anchors.right: size.visible ? size.left : parent.right
            anchors.left: parent.left
            anchors.rightMargin: size.visible ? root.metrics.space4 : 0
            metrics: root.metrics
            elide: Text.ElideRight
            color: root.tint
            text: root.transfer.games === 0 ? Strings.systemSoftware : root.transfer.title !== "" ? root.transfer.title : Strings.gameCount(root.transfer.games)
        }

        UiText {
            id: size

            // System software takes next to nothing.
            visible: root.transfer.games > 0
            anchors.right: parent.right
            metrics: root.metrics
            color: root.focused ? root.tint : Tokens.textSecondary
            text: Strings.size(root.transfer.total)
        }

        UiText {
            id: origin

            anchors.top: title.bottom
            width: parent.width
            metrics: root.metrics
            textStyle: UiText.Caption
            color: Tokens.textSecondary
            elide: Text.ElideRight
            //: Where a transfer comes from: %1 is the name of the USB drive.
            text: root.transfer.drive !== "" ? qsTr("USB drive “%1”").arg(root.transfer.drive) : qsTr("USB drive")
        }

        UiText {
            anchors.top: origin.bottom
            metrics: root.metrics
            textStyle: UiText.Caption
            color: Tokens.textSecondary
            font.features: {
                "tnum": 1
            }
            text: Strings.share(root.transfer.copied, root.transfer.total)
        }

        UiText {
            anchors.top: origin.bottom
            anchors.right: parent.right
            visible: root.transfer.remaining >= 0
            metrics: root.metrics
            textStyle: UiText.Caption
            color: Tokens.textSecondary
            text: Strings.timeLeft(root.transfer.remaining)
        }
    }
}

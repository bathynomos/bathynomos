import QtQuick
import BathynomOS.Design

// What a row says of the achievements of a game, or of all of them: a name and how many
// are unlocked, what tells it from its like, and a bar.
Item {
    id: root

    required property Metrics metrics
    required property bool focused
    property alias name: name.text
    property alias detail: detail.text
    property alias value: value.text
    property alias share: bar.share

    implicitHeight: metrics.bodyLine + metrics.captionLine + metrics.space2 + bar.height

    UiText {
        id: name

        anchors.left: parent.left
        anchors.right: complete.visible ? complete.left : value.left
        anchors.rightMargin: root.metrics.space4
        metrics: root.metrics
        elide: Text.ElideRight
    }

    Icon {
        id: complete

        anchors.right: value.left
        anchors.rightMargin: root.metrics.space3
        anchors.verticalCenter: value.verticalCenter
        visible: root.share === 1
        size: root.metrics.chevronSize
        name: "trophy"
        color: value.color
    }

    UiText {
        id: value

        anchors.right: parent.right
        metrics: root.metrics
        color: root.focused ? Tokens.textPrimary : Tokens.textSecondary
        font.features: {
            "tnum": 1
        }
    }

    UiText {
        id: detail

        y: root.metrics.bodyLine
        width: parent.width
        metrics: root.metrics
        textStyle: UiText.Caption
        color: Tokens.textSecondary
        elide: Text.ElideRight
    }

    ProgressBar {
        id: bar

        anchors.bottom: parent.bottom
        width: parent.width
        height: root.metrics.sliderTrack
        metrics: root.metrics
    }
}

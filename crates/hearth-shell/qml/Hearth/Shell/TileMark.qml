import QtQuick
import Hearth.Design

// What a tile says of the state of its game, at its top left.
Rectangle {
    id: root

    required property Metrics metrics
    // A Phosphor name.
    required property string icon
    property color tint: Tokens.textPrimary

    x: metrics.space3
    y: metrics.space3
    width: metrics.playerDot
    height: width
    radius: metrics.radiusSmall
    color: Tokens.bgElevated

    Icon {
        anchors.centerIn: parent
        size: root.metrics.captionSize
        name: root.icon
        color: root.tint
    }
}

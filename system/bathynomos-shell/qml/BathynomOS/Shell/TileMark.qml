import QtQuick
import BathynomOS.Design

// What a tile says of the state of its game, at its top left, or at its top right for the state
// of where the game is.
Rectangle {
    id: root

    required property Metrics metrics
    required property string icon
    property bool atRight: false

    x: atRight ? parent.width - width - metrics.space3 : metrics.space3
    y: metrics.space3
    width: metrics.playerDot
    height: width
    radius: metrics.radiusSmall
    color: Tokens.bgElevated

    Icon {
        anchors.centerIn: parent
        size: root.metrics.chevronSize
        name: root.icon
        color: Tokens.textPrimary
    }
}

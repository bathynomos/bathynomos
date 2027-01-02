import QtQuick
import BathynomOS.Design

// How much of a title is behind the player, over any picture.
Rectangle {
    id: root

    required property Metrics metrics
    // From 0 to 1.
    required property real share

    implicitHeight: metrics.sliderTrack
    radius: height / 2
    color: Qt.alpha(Tokens.textOverScrim, 0.35)

    Rectangle {
        width: Math.max(height, parent.width * Math.min(1, root.share))
        height: parent.height
        visible: root.share > 0
        radius: height / 2
        color: Tokens.textOverScrim
    }
}

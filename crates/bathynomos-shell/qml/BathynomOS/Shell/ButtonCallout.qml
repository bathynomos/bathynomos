import QtQuick
import BathynomOS.Design

// What a button of the controller does in the game, beside the drawing of the
// controller: the button on the side of the drawing.
RowFrame {
    id: root

    required property bool onLeft
    // What is printed on the button.
    default property alias glyph: glyph.data
    property alias text: label.text

    readonly property real labelMargin: metrics.narrow ? metrics.space2 : metrics.space3

    color: focused ? Tokens.bgElevated : Tokens.bgRaised

    Item {
        id: glyph

        anchors.left: root.onLeft ? undefined : parent.left
        anchors.right: root.onLeft ? parent.right : undefined
        anchors.margins: root.metrics.narrow ? root.metrics.space2 : root.metrics.space4
        anchors.verticalCenter: parent.verticalCenter
        width: childrenRect.width
        height: root.metrics.calloutGlyph
    }

    UiText {
        id: label

        anchors.left: root.onLeft ? parent.left : glyph.right
        anchors.right: root.onLeft ? glyph.left : parent.right
        anchors.leftMargin: root.labelMargin
        anchors.rightMargin: root.labelMargin
        anchors.top: parent.top
        anchors.bottom: parent.bottom
        metrics: root.metrics
        horizontalAlignment: root.onLeft ? Text.AlignRight : Text.AlignLeft
        color: root.tint
    }
}

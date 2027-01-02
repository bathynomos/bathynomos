import QtQuick
import BathynomOS.Design

// What is printed on a button of the player's controller or machine: a glyph,
// or a word on the shape of a bar, which is wider than a glyph.
Item {
    id: root

    required property Metrics metrics
    // Of `controllerButtons` or `gameButtonChoices`; null for none.
    required property var button
    required property int buttonLabels
    property real size: metrics.glyphSize
    property color color: Tokens.textSecondary

    readonly property string word: button?.word ?? ""

    implicitWidth: word === "" ? size : bar.width
    implicitHeight: size

    ButtonGlyph {
        visible: root.word === ""
        name: root.button?.glyph || ControllerGlyphs.glyph(root.button?.place ?? -1, root.buttonLabels)
        size: root.size
        color: root.color
    }

    Rectangle {
        id: bar

        visible: root.word !== ""
        anchors.verticalCenter: parent.verticalCenter
        width: label.implicitWidth + root.metrics.space3
        height: root.metrics.printedWordHeight
        radius: height / 2
        color: root.color

        Text {
            id: label

            anchors.centerIn: parent
            // The line is lower than the typeface's own, which `Text` keeps.
            height: lineHeight
            text: root.word
            textFormat: Text.PlainText
            color: Tokens.bgBase
            font.family: Tokens.fontFamily
            font.weight: Tokens.printedWeight
            font.pixelSize: root.metrics.printedWordSize
            lineHeightMode: Text.FixedHeight
            lineHeight: root.metrics.printedWordLine
        }
    }
}

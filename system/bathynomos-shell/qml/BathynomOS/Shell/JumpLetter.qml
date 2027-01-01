import QtQuick
import BathynomOS.Design

// The letter that a jump reached, for a moment over the list or grid that it
// covers.
Item {
    id: root

    required property Metrics metrics

    function show(letter) {
        text.text = letter;
        end.restart();
    }

    visible: end.running

    Timer {
        id: end

        interval: Tokens.jumpLetterDuration
    }

    Rectangle {
        anchors.fill: parent
        color: Qt.alpha(Tokens.bgBase, 0.4)
    }

    Rectangle {
        anchors.centerIn: parent
        width: root.metrics.jumpLetter
        height: width
        radius: root.metrics.radiusLarge
        color: Tokens.bgOverlay
        border.color: Qt.tint(color, Tokens.edge)
        border.width: root.metrics.lineWidth

        UiText {
            id: text

            anchors.centerIn: parent
            metrics: root.metrics
            textStyle: UiText.Display
        }
    }
}

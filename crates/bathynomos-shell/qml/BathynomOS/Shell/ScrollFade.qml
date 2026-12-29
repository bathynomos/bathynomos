import QtQuick
import BathynomOS.Design

// The edge of a list or a text that goes on past it: what shows there fades.
Rectangle {
    id: root

    required property Metrics metrics
    // How far it goes on.
    required property real hidden
    property bool atTop: false

    height: metrics.hintFade
    opacity: Math.max(0, Math.min(1, hidden / height))
    rotation: atTop ? 180 : 0
    gradient: Gradient {
        GradientStop {
            position: 0
            color: Qt.alpha(Tokens.bgBase, 0)
        }
        GradientStop {
            position: 1
            color: Tokens.bgBase
        }
    }
}

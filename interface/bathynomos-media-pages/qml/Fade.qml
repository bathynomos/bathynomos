import QtQuick
import BathynomOS.Design

// Into the ground of the page, from its top to its bottom.
Rectangle {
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

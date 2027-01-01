import QtQuick
import QtQuick.Shapes
import BathynomOS.Design

// The woodlouse of the logo, rolled into a ball: the O of the name, and the sign that
// stands alone. Its gaps are empty.
Item {
    id: root

    property real diameter: 0
    // How far its eye is shut, from 0 to 1.
    property real shut: 0
    property color color: Tokens.textPrimary
    property real bodyOpacity: 1
    property real eyeOpacity: 1

    // The height of the capitals beside it, which sets the weight of its gaps.
    readonly property real capitals: factor * Logo.height
    readonly property real factor: diameter / (2 * Logo.ballRadius)

    implicitWidth: diameter
    implicitHeight: diameter

    component Part: Shape {
        id: part

        required property string path
        required property color color

        preferredRendererType: Shape.CurveRenderer
        x: Logo.ballRadius - Logo.middle(root.capitals)
        y: Logo.ballRadius - Logo.height / 2
        visible: opacity > 0

        ShapePath {
            fillColor: part.color
            strokeWidth: -1

            PathSvg {
                path: part.path
            }
        }
    }

    Item {
        scale: root.factor
        transformOrigin: Item.TopLeft

        Part {
            path: Logo.ball(root.capitals, root.shut)
            color: root.color
            opacity: root.bodyOpacity
        }

        Part {
            path: Logo.eye(root.capitals, root.shut)
            color: Logo.eyeColor
            opacity: root.eyeOpacity
        }
    }
}

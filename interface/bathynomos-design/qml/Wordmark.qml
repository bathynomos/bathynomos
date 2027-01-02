import QtQuick
import QtQuick.Shapes
import BathynomOS.Design

// BathynomOS's logo: the name, whose O is a woodlouse rolled into a ball. The only brand
// element, a picture and not text. Still by default; the boot scene rolls the ball
// along the name.
Item {
    id: root

    required property Metrics metrics
    // The height of the capitals.
    property real size: metrics.wordmarkSize
    readonly property real factor: size / Logo.height

    // Where the letters end and where the middle of the ball is, across, in the units
    // of the drawing.
    property real lettersEnd: Logo.width(size)
    property real ballX: Logo.middle(size)
    property real lettersOpacity: 1
    readonly property alias ball: ball
    property color color: Tokens.textPrimary
    // Of what is under it.
    property color surface: Tokens.bgBase

    implicitWidth: Logo.width(size) * factor
    implicitHeight: size

    Accessible.role: Accessible.Graphic
    Accessible.name: "BathynomOS"

    Item {
        // The tail of the y goes under the line.
        width: root.lettersEnd * root.factor
        height: 2 * root.height
        clip: root.lettersEnd < Logo.width(root.size)
        opacity: root.lettersOpacity
        visible: opacity > 0 && width > 0

        Shape {
            preferredRendererType: Shape.CurveRenderer
            scale: root.factor
            transformOrigin: Item.TopLeft

            ShapePath {
                fillColor: root.color
                strokeWidth: -1

                PathSvg {
                    path: Logo.letters(root.size)
                }
            }
        }
    }

    // Hides the letters behind the gaps of the ball as it rolls over them.
    Rectangle {
        anchors.fill: ball
        radius: width / 2
        color: root.surface
        visible: ball.visible && root.lettersEnd < Logo.width(root.size)
    }

    LogoBall {
        id: ball

        x: root.ballX * root.factor - width / 2
        y: (root.height - height) / 2
        diameter: 2 * Logo.ballRadius * root.factor
        color: root.color
    }
}

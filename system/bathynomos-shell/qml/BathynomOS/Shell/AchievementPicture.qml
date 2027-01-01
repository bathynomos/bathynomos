import QtQuick
import QtQuick.Shapes
import BathynomOS.Design

// The picture of an achievement, dimmed while it is locked; a plain tile until the
// console has it. It is small, so it is read whole, once for every place that
// shows it.
Rectangle {
    id: root

    required property Metrics metrics
    // Empty for one that the console does not have.
    required property url picture
    required property bool locked

    radius: metrics.radiusSmall
    color: Tokens.stroke

    Image {
        id: art

        visible: false
        source: root.picture
        asynchronous: true
        mipmap: true
    }

    // A fill item is drawn at its own size; the transform scales it to the tile.
    Shape {
        anchors.fill: parent
        visible: art.status === Image.Ready
        preferredRendererType: Shape.CurveRenderer

        ShapePath {
            strokeWidth: -1
            fillItem: art
            fillTransform: PlanarTransform.fromScale(root.width / Math.max(1, art.width), root.height / Math.max(1, art.height))

            PathRectangle {
                width: root.width
                height: root.height
                radius: root.radius
            }
        }
    }

    Rectangle {
        anchors.fill: parent
        visible: root.locked
        radius: root.radius
        color: Tokens.scrim
    }
}

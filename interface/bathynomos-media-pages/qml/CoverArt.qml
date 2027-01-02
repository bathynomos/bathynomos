import QtQuick
import QtQuick.Shapes
import BathynomOS.Design

// A cover that fills its place, whose corners are cut without a layer: a row would pay
// for one at each tile.
Shape {
    id: root

    // Empty for none.
    required property url cover
    property real leftRadius: 0
    property real rightRadius: 0

    // Whether there is a cover, or will be once it is read.
    readonly property bool covered: cover.toString() !== "" && art.status !== Image.Error

    preferredRendererType: Shape.CurveRenderer

    Image {
        id: art

        visible: false
        source: root.cover
        sourceSize.height: Math.ceil(root.height * Screen.devicePixelRatio)
        asynchronous: true
        mipmap: true
    }

    ShapePath {
        readonly property real fill: Math.max(root.width / Math.max(1, art.width), root.height / Math.max(1, art.height))
        // A fill is drawn by the pixels of the screen, and placed by those of the window.
        readonly property real level: fill * Screen.devicePixelRatio

        strokeWidth: -1
        fillColor: "transparent"
        fillItem: art.status === Image.Ready ? art : null
        fillTransform: PlanarTransform.fromAffineMatrix(level, 0, 0, level, (root.width - art.width * fill) / 2, (root.height - art.height * fill) / 2)

        PathRectangle {
            width: root.width
            height: root.height
            topLeftRadius: root.leftRadius
            bottomLeftRadius: root.leftRadius
            topRightRadius: root.rightRadius
            bottomRightRadius: root.rightRadius
        }
    }
}

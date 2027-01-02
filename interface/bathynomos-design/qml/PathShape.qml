import QtQuick
import QtQuick.Shapes

// One SVG path, a square drawing scaled to `size` and filled in `color`.
Item {
    id: root

    required property string path
    required property real size
    // The side of the drawing in the path's units, and the distance of its
    // top left from the path's origin on both axes.
    required property real drawingSize
    property real drawingOffset: 0
    property color color
    // Prepared beside the scene, and seen one picture later. For the rows that a list
    // creates: Qt 6.8 never draws a shape that the scene prepared before it was
    // complete. A binding would tell it too late: write `true` itself.
    property alias asynchronous: shape.asynchronous

    readonly property real factor: size / drawingSize

    implicitWidth: size
    implicitHeight: size

    Shape {
        id: shape

        x: -root.drawingOffset * root.factor
        y: x
        preferredRendererType: Shape.CurveRenderer

        ShapePath {
            scale: Qt.size(root.factor, root.factor)
            fillColor: root.color
            // The curve renderer of Qt 6.8 drops the last part of some
            // drawings under the winding rule. No vendored drawing overlaps
            // itself, so both rules fill the same shape.
            fillRule: ShapePath.OddEvenFill
            strokeWidth: -1

            PathSvg {
                path: root.path
            }
        }
    }
}

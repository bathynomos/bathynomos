import QtQuick
import QtQuick.Shapes
import BathynomOS.Design

// How fast a download went over the last minute, a line over its filled area.
Item {
    id: root

    required property Metrics metrics
    // Bytes a second, a sample a second, the oldest first; the last one is at the
    // right.
    required property var samples
    // How many samples the width holds.
    property int capacity: 60

    readonly property real highest: samples.reduce((highest, sample) => Math.max(highest, sample), 1)
    readonly property var line: samples.map((sample, index) => Qt.point(width * (1 - (samples.length - 1 - index) / (capacity - 1)), (height - metrics.calloutLineLit) * (1 - sample / highest) + metrics.calloutLineLit / 2))

    Shape {
        anchors.fill: parent
        visible: root.line.length > 1
        preferredRendererType: Shape.CurveRenderer

        ShapePath {
            strokeWidth: -1
            fillColor: Tokens.strokeStrong

            PathPolyline {
                path: root.line.length > 1 ? [Qt.point(root.line[0].x, root.height), ...root.line, Qt.point(root.width, root.height), Qt.point(root.line[0].x, root.height)] : []
            }
        }

        ShapePath {
            strokeWidth: root.metrics.calloutLineLit
            strokeColor: Tokens.accent
            fillColor: "transparent"
            joinStyle: ShapePath.RoundJoin
            capStyle: ShapePath.RoundCap

            PathPolyline {
                path: root.line
            }
        }
    }

    Rectangle {
        anchors.bottom: parent.bottom
        width: parent.width
        height: Math.max(1, root.metrics.calloutLineLit / 2)
        color: Tokens.strokeStrong
    }
}

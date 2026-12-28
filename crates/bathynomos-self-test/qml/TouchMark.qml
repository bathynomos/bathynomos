import QtQuick
import BathynomOS.Design
import BathynomOS.SelfTest

// The circle to touch in a corner of the screen, and where fingers land.
Item {
    id: root

    required property SelfTestController controller
    required property Metrics metrics

    Rectangle {
        x: root.controller.markX * root.width - width / 2
        y: root.controller.markY * root.height - height / 2
        width: root.metrics.touchTarget
        height: width
        radius: width / 2
        color: Tokens.focusFill
    }

    MultiPointTouchArea {
        anchors.fill: parent
        mouseEnabled: false
        onPressed: points => points.forEach(point => root.controller.touched(point.x / width, point.y / height))
    }
}

pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design

// The four face buttons of a controller, with what is printed on them: nothing
// while it is not known.
Item {
    id: root

    required property Metrics metrics
    required property int buttonLabels

    // Three buttons across, at the sides of a small margin.
    readonly property real button: (height - 2 * metrics.space5) / 3

    implicitHeight: metrics.previewHeight

    Repeater {
        model: [
            {
                place: Controller.TopButton,
                across: 0,
                down: -1
            },
            {
                place: Controller.LeftButton,
                across: -1,
                down: 0
            },
            {
                place: Controller.RightButton,
                across: 1,
                down: 0
            },
            {
                place: Controller.BottomButton,
                across: 0,
                down: 1
            }
        ]

        delegate: Item {
            id: face

            required property var modelData

            x: (root.width - width) / 2 + modelData.across * width
            y: (root.height - height) / 2 + modelData.down * height
            width: root.button
            height: width

            Rectangle {
                anchors.fill: parent
                visible: root.buttonLabels === Controller.Position
                radius: width / 2
                color: "transparent"
                border.color: Tokens.textSecondary
                border.width: root.metrics.focusFrameWidth
            }

            ControllerGlyph {
                visible: root.buttonLabels !== Controller.Position
                place: face.modelData.place
                buttonLabels: root.buttonLabels
                size: root.button
                color: Tokens.textPrimary
            }
        }
    }
}

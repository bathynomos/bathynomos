pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design

// The buttons of a dialog, from the body's x across the content width, which
// they share, or one under the other (templates.md, T6).
Grid {
    id: root

    required property Metrics metrics
    // In their order.
    required property list<string> labels
    required property int focusIndex
    // Whether a pending request holds them.
    property bool held: false
    // Whether the last one, which acts, has nothing to do for now.
    property bool lastHeld: false
    property bool takesTouch: false
    // Whether each takes the whole width: more than two do not fit side by side.
    property bool stacked: false

    signal tapped(int index, int finger)

    columns: stacked ? 1 : labels.length
    spacing: metrics.space3

    Repeater {
        model: root.labels

        delegate: PillButton {
            id: button

            required property int index
            required property string modelData

            width: (root.width - (root.columns - 1) * root.spacing) / root.columns
            metrics: root.metrics
            focused: index === root.focusIndex
            held: root.held || root.lastHeld && index === root.labels.length - 1
            text: modelData
            touched: tap.pressed

            Tap {
                id: tap

                metrics: root.metrics
                enabled: root.takesTouch
                onTapped: point => root.tapped(button.index, point.id)
            }
        }
    }
}

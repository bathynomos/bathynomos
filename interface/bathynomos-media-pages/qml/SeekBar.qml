pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design

// Where the player is in what is read or played, which a finger can change.
Item {
    id: root

    required property Metrics metrics
    // From 0 to `last`.
    required property int value
    required property int last
    required property bool focused
    // Whether the end is on the left.
    property bool goesLeft: false
    // The place that a jump left, which is marked; -1 for none.
    property int mark: -1
    // Where the parts of it start, such as the scenes of a film.
    property var parts: []
    // The place under the finger that looks for one, or -1.
    property int sought: -1

    readonly property real gone: along(sought < 0 ? value : sought)

    signal chosen(place: int)
    // The system took the finger.
    signal canceled

    // How far a place is from the start: the knob stays between the ends of the bar.
    function along(place: int): real {
        return knob.width / 2 + place / Math.max(1, last) * (width - knob.width);
    }

    implicitHeight: metrics.sliderKnob

    Rectangle {
        anchors.verticalCenter: parent.verticalCenter
        width: parent.width
        height: root.metrics.sliderTrack
        radius: height / 2
        color: Tokens.strokeStrong

        Rectangle {
            x: root.goesLeft ? parent.width - width : 0
            width: root.gone
            height: parent.height
            radius: parent.radius
            color: Tokens.accent
        }

        Repeater {
            model: root.parts

            delegate: Rectangle {
                required property int modelData

                x: (root.goesLeft ? root.width - root.along(modelData) : root.along(modelData)) - width / 2
                width: root.metrics.sliderTrack / 2
                height: root.metrics.sliderTrack
                color: Tokens.bgBase
            }
        }

        Rectangle {
            x: (root.goesLeft ? parent.width - root.along(root.mark) : root.along(root.mark)) - width / 2
            y: (parent.height - height) / 2
            visible: root.mark >= 0
            width: root.metrics.sliderTrack / 2
            height: root.metrics.sliderKnob
            color: Tokens.textPrimary
        }
    }

    Rectangle {
        id: knob

        x: (root.goesLeft ? root.width - root.gone : root.gone) - width / 2
        // Not an anchor, which rounds to a logical pixel.
        y: (parent.height - height) / 2
        width: root.metrics.sliderKnob
        height: width
        radius: width / 2
        color: Tokens.accent

        FocusRing {
            visible: root.focused
            metrics: root.metrics
            targetRadius: knob.radius
        }
    }

    MultiPointTouchArea {
        function seek(points): void {
            const at = Math.min(Math.max(0, (points[0].x - knob.width / 2) / (width - knob.width)), 1);
            root.sought = Math.round((root.goesLeft ? 1 - at : at) * root.last);
        }

        anchors.centerIn: parent
        width: parent.width
        height: root.metrics.touchTarget
        maximumTouchPoints: 1
        mouseEnabled: false
        onPressed: points => seek(points)
        onUpdated: points => seek(points)
        onReleased: {
            root.chosen(root.sought);
            root.sought = -1;
        }
        onCanceled: {
            root.canceled();
            root.sought = -1;
        }
    }
}

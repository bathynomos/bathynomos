import QtQuick
import BathynomOS.Design

// Whether a setting is on: the knob at the right, on an accent track.
Rectangle {
    id: root

    required property Metrics metrics
    required property bool on

    width: metrics.toggleWidth
    height: metrics.toggleHeight
    radius: height / 2
    color: on ? Tokens.accent : Tokens.strokeStrong

    // Where the knob is, from 0, off, to 1, on.
    property real position: on ? 1 : 0

    Behavior on color {
        ColorAnimation {
            duration: Tokens.durationFast
        }
    }
    Behavior on position {
        enabled: !Motion.reduced

        SpringAnimation {
            spring: Tokens.liftSpring
            damping: Tokens.liftDamping
            epsilon: Tokens.liftEpsilon
        }
    }

    Rectangle {
        // An anchor would round this to a logical pixel, which is several of a phone's.
        y: root.metrics.space1
        x: root.metrics.space1 + root.position * (parent.width - width - 2 * root.metrics.space1)
        width: height
        height: parent.height - 2 * root.metrics.space1
        radius: height / 2
        color: root.on ? Tokens.textOnAccent : Tokens.textSecondary
    }
}

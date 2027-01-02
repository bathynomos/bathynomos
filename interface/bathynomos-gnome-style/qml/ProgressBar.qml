import QtQuick
import QtQuick.Templates as T
import BathynomOS.Gnome

T.ProgressBar {
    id: control

    implicitWidth: implicitBackgroundWidth
    implicitHeight: Tokens.barHeight

    background: Rectangle {
        implicitWidth: Tokens.fieldWidth
        radius: height / 2
        color: Tokens.faded(Tokens.text, Tokens.trough)
    }
    contentItem: Item {
        Rectangle {
            id: bar

            // Where it is between the ends, while nothing says how much is done.
            property real travel

            readonly property real start: control.indeterminate ? travel * (parent.width - width) : 0

            x: control.mirrored ? parent.width - width - start : start
            width: control.indeterminate ? Tokens.travelling * parent.width : Math.max(height, control.position * parent.width)
            height: parent.height
            radius: height / 2
            color: Tokens.accent

            SequentialAnimation on travel {
                running: control.indeterminate && control.visible
                loops: Animation.Infinite

                NumberAnimation {
                    to: 1
                    duration: Tokens.slow
                    easing.type: Easing.InOutSine
                }
                NumberAnimation {
                    to: 0
                    duration: Tokens.slow
                    easing.type: Easing.InOutSine
                }
            }
        }
    }
}

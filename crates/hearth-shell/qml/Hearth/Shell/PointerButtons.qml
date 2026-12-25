pragma ComponentBehavior: Bound

import QtQuick
import Hearth.Design
import Hearth.Shell

// What the buttons of the controller do to the pointer of a program that needs one.
Column {
    id: root

    required property ShellController shell
    required property Metrics metrics

    spacing: metrics.space3

    component PointerButton: Row {
        id: line

        required property int place
        required property string use

        spacing: root.metrics.space3

        ControllerGlyph {
            anchors.verticalCenter: parent.verticalCenter
            place: line.place
            buttonLabels: root.shell.buttonLabels
            size: root.metrics.glyphSize
            color: Tokens.textPrimary
        }

        UiText {
            anchors.verticalCenter: parent.verticalCenter
            metrics: root.metrics
            text: line.use
        }
    }

    PointerButton {
        place: root.shell.confirmsRight ? Controller.RightButton : Controller.BottomButton
        //: What a button of the controller does to a pointer, as the left button of a mouse.
        use: qsTr("Click, or drag while held")
    }

    PointerButton {
        place: Controller.LeftButton
        //: What a button of the controller does to a pointer, as the right button of a mouse.
        use: qsTr("Right click")
    }
}

import QtQuick
import BathynomOS.Design

// A round button with its name under it, in a line of them.
Item {
    id: root

    required property Metrics metrics
    required property string icon
    required property string text
    property bool focused: false
    // Whether A only says why nothing happens.
    property alias held: button.held
    property alias touched: button.touched
    // Whether what it stands for is on, for one that turns something on and off.
    property alias on: button.on
    // Whether the name shows without the focus.
    property bool named: true
    // Between which the name stays, from the left of the button.
    property real nameFrom: -Infinity
    property real nameTo: Infinity
    // The width that the button takes with its name.
    readonly property real fullWidth: Math.max(button.width, name.implicitWidth)

    width: named ? fullWidth : button.width
    height: name.y + name.height

    SystemButton {
        id: button

        anchors.horizontalCenter: parent.horizontalCenter
        metrics: root.metrics
        icon: root.icon
        focused: root.focused
    }

    UiText {
        id: name

        x: Math.max(root.nameFrom, Math.min((root.width - width) / 2, root.nameTo - width))
        y: button.height + root.metrics.space3
        visible: root.named || root.focused
        metrics: root.metrics
        textStyle: UiText.Label
        color: root.focused ? Tokens.textPrimary : Tokens.textSecondary
        text: root.text
    }
}

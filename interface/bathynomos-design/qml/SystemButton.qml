import QtQuick
import BathynomOS.Design

// A round button; focused, it inverts and shows its label under it, if it has
// one.
Rectangle {
    id: root

    required property Metrics metrics
    required property string icon
    // Empty where the name is written beside the button, or not at all.
    property string text
    property bool focused: false
    // Whether A only says why nothing happens.
    property bool held: false
    property bool touched: false
    // Whether what it stands for is on, for one that turns something on and off.
    property bool on: false
    // Whether its label shows under it while it is focused.
    property bool labelled: true
    // Whether nothing else sets it off from what is around it.
    property bool outlined: true
    property real iconSize: metrics.systemButtonIcon

    width: metrics.systemButton
    height: width
    radius: height / 2
    transform: Lift {
        target: root
        focused: root.focused
        touched: root.touched
        focusScale: Tokens.buttonFocusScale
    }
    color: focused && !held ? Tokens.focusFill : Tokens.bgElevated
    border.color: outlined ? Qt.tint(color, Tokens.edge) : color
    border.width: metrics.lineWidth

    Icon {
        anchors.centerIn: parent
        size: root.iconSize
        name: root.icon
        color: root.held ? Tokens.textDisabled : root.focused ? Tokens.textOnFocus : Tokens.textPrimary
    }

    Rectangle {
        anchors.horizontalCenter: parent.horizontalCenter
        y: parent.height - height - root.metrics.space2
        visible: root.on
        width: root.metrics.space2
        height: width
        radius: width / 2
        color: root.focused ? Tokens.textOnFocus : Tokens.textPrimary
    }

    FocusRing {
        visible: root.focused
        metrics: root.metrics
        targetRadius: root.radius
    }

    UiText {
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.top: parent.bottom
        anchors.topMargin: root.metrics.space4
        visible: root.focused && root.labelled
        metrics: root.metrics
        textStyle: UiText.Label
        text: root.text
    }
}

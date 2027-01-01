import QtQuick
import BathynomOS.Design

// What a title is called, by its logo if it has one, and its facts on one line.
Column {
    id: root

    required property Metrics metrics
    required property string name
    required property string facts
    // Empty for none.
    property url logo

    spacing: metrics.space3

    Image {
        id: lettering

        width: root.width
        height: 1.3 * root.metrics.displayLine
        visible: status === Image.Ready
        source: root.logo
        sourceSize.height: Math.ceil(height * Screen.devicePixelRatio)
        asynchronous: true
        fillMode: Image.PreserveAspectFit
        horizontalAlignment: Image.AlignLeft
    }

    UiText {
        width: root.width
        visible: !lettering.visible
        metrics: root.metrics
        textStyle: UiText.Display
        text: root.name
        elide: Text.ElideRight
    }

    UiText {
        width: root.width
        metrics: root.metrics
        textStyle: UiText.Label
        color: Tokens.textSecondary
        text: root.facts
        elide: Text.ElideRight
    }
}

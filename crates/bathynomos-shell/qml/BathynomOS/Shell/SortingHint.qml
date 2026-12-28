import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// The action of a grid that is sorted and filtered, at the right of its tabs
// (`docs/design/templates.md`, T2).
Row {
    id: root

    required property ShellController shell
    required property Metrics metrics

    spacing: metrics.hintGlyphGap

    ControllerGlyph {
        anchors.verticalCenter: parent.verticalCenter
        place: Controller.TopButton
        buttonLabels: root.shell.buttonLabels
        size: root.metrics.glyphSize
        color: Tokens.textPrimary
    }

    Icon {
        anchors.verticalCenter: parent.verticalCenter
        visible: root.metrics.narrow
        size: root.metrics.iconSize
        name: "arrows-down-up"
        color: Tokens.textPrimary
    }

    UiText {
        anchors.verticalCenter: parent.verticalCenter
        visible: !root.metrics.narrow
        metrics: root.metrics
        textStyle: UiText.Label
        text: Strings.sortAndFilter
    }
}

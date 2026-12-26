import QtQuick
import Hearth.Design
import Hearth.Shell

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

    UiText {
        anchors.verticalCenter: parent.verticalCenter
        metrics: root.metrics
        textStyle: UiText.Label
        text: Strings.sortAndFilter
    }
}

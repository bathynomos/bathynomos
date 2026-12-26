import QtQuick
import Hearth.Design

// What a page waits for, beside a spinner while it does.
Row {
    id: root

    required property Metrics metrics
    required property string text
    property bool waits: true

    spacing: metrics.iconGap

    Spinner {
        id: spinner

        visible: root.waits
        metrics: root.metrics
        size: root.metrics.iconRow
        color: Tokens.textTertiary
    }

    UiText {
        // Its first line is level with the spinner.
        topPadding: (spinner.height - root.metrics.bodyLine) / 2
        width: root.width - (root.waits ? spinner.width + root.spacing : 0)
        metrics: root.metrics
        color: Tokens.textTertiary
        wrapMode: Text.Wrap
        text: root.text
    }
}

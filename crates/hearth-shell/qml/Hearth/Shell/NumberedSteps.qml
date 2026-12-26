pragma ComponentBehavior: Bound

import QtQuick
import Hearth.Design

// What to do on a computer, one step after the other.
Column {
    id: root

    required property Metrics metrics
    required property list<string> steps

    spacing: metrics.space5

    Repeater {
        model: root.steps

        delegate: Row {
            id: row

            required property int index
            required property string modelData

            width: parent?.width ?? 0
            spacing: root.metrics.space4

            UiText {
                id: number

                metrics: root.metrics
                color: Tokens.textTertiary
                font.features: {
                    "tnum": 1
                }
                text: row.index + 1
            }

            UiText {
                width: row.width - number.width - row.spacing
                metrics: root.metrics
                wrapMode: Text.Wrap
                text: row.modelData
            }
        }
    }
}

pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design

// What can be done with a title, on one line: the main action, then round
// buttons with their names.
Row {
    id: root

    required property Metrics metrics
    // The main action and its icon; empty where there is none.
    required property string action
    required property string icon
    // `icon` and `text` of the others, and whether what they stand for is `on`.
    required property list<var> others
    // 0 is the main action, whether there is one or not, and -1 none.
    property int focusIndex: 0
    // The width that the line may take.
    required property real room

    // Set where a tap beside them counts too, and nothing scrolls: they then keep the
    // finger for themselves.
    property bool overPicture: false

    // A finger touched one of them, by its place as `focusIndex` tells it.
    signal chosen(index: int)

    readonly property var shown: Array.from(children).filter(item => item.visible && (item instanceof PillButton || item instanceof NamedButton))
    readonly property int gaps: Math.max(1, shown.length - 1)
    readonly property real wideGap: metrics.narrow ? metrics.space5 : metrics.space6
    // Another line beside this one, whose names show when those of this one do.
    property ActionRow pair: null
    // Every name shows when they all fit; otherwise that of the focused button.
    readonly property bool named: fits && (pair?.fits ?? true)
    readonly property bool fits: fullWidth <= room
    // The width of the line with every name.
    readonly property real fullWidth: shown.reduce((sum, item) => sum + (item.fullWidth ?? item.width), gaps * wideGap)

    spacing: Math.min(wideGap, (room - shown.reduce((sum, item) => sum + item.width, 0)) / gaps)

    PillButton {
        visible: root.action !== ""
        y: (root.metrics.systemButton - height) / 2
        metrics: root.metrics
        focused: root.focusIndex === 0
        icon: root.icon
        text: root.action
        touched: mainFinger.pressed

        Tap {
            id: mainFinger

            metrics: root.metrics
            alone: root.overPicture
            onTapped: root.chosen(0)
        }
    }

    Repeater {
        model: root.others

        delegate: NamedButton {
            id: other

            required property int index
            required property var modelData

            metrics: root.metrics
            icon: modelData.icon
            text: modelData.text
            on: modelData.on === true
            named: root.named
            nameFrom: -x
            nameTo: root.room - x
            focused: root.focusIndex === index + 1
            touched: finger.pressed

            Tap {
                id: finger

                metrics: root.metrics
                alone: root.overPicture
                onTapped: root.chosen(other.index + 1)
            }
        }
    }
}

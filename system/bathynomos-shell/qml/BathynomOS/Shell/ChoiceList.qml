pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design

// A list of ChoiceRows, each as high as the tallest.
EvenList {
    id: root

    required property bool showsFocus
    // A `{ player, icon, picture, locked, text, avatar, detail, value, checked, held, busy }`
    // for each row; all but the text may be left out.
    required property var rows
    property color checkColor: Tokens.textPrimary

    count: rows.length
    rowHeight: ruler.implicitHeight

    ChoiceRow {
        id: ruler

        // The row with the highest second line: a value, then a detail; or the first one.
        readonly property var entry: root.rows.find(row => stacks(row.text, row.value ?? "", row.checked ?? false)) ?? root.rows.find(row => (row.detail ?? "") !== "") ?? root.rows[0]

        visible: false
        width: root.width
        metrics: root.metrics
        player: root.rows[0]?.player ?? 0
        icon: root.rows[0]?.icon ?? ""
        picture: root.rows[0]?.picture ?? null
        text: entry?.text ?? ""
        detail: entry?.detail ?? ""
        value: entry?.value ?? ""
        checked: entry?.checked ?? false
    }

    Repeater {
        model: root.made

        delegate: ChoiceRow {
            required property int index
            readonly property int place: root.placeOf(index)
            readonly property var modelData: root.rows[place] ?? ({
                    text: ""
                })

            y: place * root.rowHeight
            width: root.width
            height: root.rowHeight
            metrics: root.metrics
            player: modelData.player ?? 0
            icon: modelData.icon ?? ""
            picture: modelData.picture ?? null
            locked: modelData.locked ?? false
            text: modelData.text
            avatar: modelData.avatar ?? null
            detail: modelData.detail ?? ""
            value: modelData.value ?? ""
            checked: modelData.checked ?? false
            held: modelData.held ?? false
            busy: modelData.busy ?? false
            checkColor: root.checkColor
            focused: place === root.focusIndex && root.showsFocus
        }
    }
}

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

    // The rows that need more than two lines, one for each height that they may have:
    // there may be thousands.
    readonly property var tallRows: {
        const kinds = new Map();
        for (const row of rows) {
            if (!ruler.isTall(row))
                continue;
            const checked = row.checked ?? false;
            kinds.set([!!row.detail, checked, ruler.wraps(row.value, checked) ? row.value : ""].join(), row);
        }
        return [...kinds.values()];
    }

    count: rows.length
    rowHeight: Math.max(ruler.implicitHeight, tall.implicitHeight)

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

    // One over the other: as high as the highest.
    Item {
        id: tall

        visible: false
        width: root.width
        implicitHeight: childrenRect.height

        Repeater {
            model: root.tallRows

            delegate: ChoiceRow {
                required property var modelData

                width: tall.width
                metrics: root.metrics
                player: ruler.player
                icon: ruler.icon
                picture: ruler.picture
                text: modelData.text
                avatar: modelData.avatar ?? null
                detail: modelData.detail ?? ""
                value: modelData.value
                checked: modelData.checked ?? false
            }
        }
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

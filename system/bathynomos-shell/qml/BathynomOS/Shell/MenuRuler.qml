import QtQuick
import BathynomOS.Design

// The height that suits every row of a long list, which makes only those that
// show: a hidden row as high as the one that takes the most lines.
MenuRow {
    id: root

    required property int count
    // What goes under a label: whether anything does, and what takes several lines.
    readonly property var under: {
        const wrapped = new Map();
        let any = false;
        for (let i = 0; i < count; ++i) {
            const row = root.entry(i);
            if (!stacks(row.text, row.value))
                continue;
            any = true;
            if (advance(row.value) > room)
                wrapped.set(row.value, row.valueLines ?? valueLines);
        }
        return {
            any: any,
            wrapped: Array.from(wrapped, ([value, lines]) => ({
                        value: value,
                        lines: lines
                    }))
        };
    }

    // The `{ text, value, valueLines }` of the row at an index, the last one where it is
    // not that of the others: each list gives its own.
    function entry(index: int): var {
        return {
            text: "",
            value: ""
        };
    }

    visible: false
    textHeight: metrics.bodyLine + (under.any ? Math.max(metrics.bodyLine, values.implicitHeight) : 0)

    // One over the other: as high as the highest.
    Item {
        id: values

        implicitHeight: childrenRect.height

        Repeater {
            model: root.under.wrapped

            delegate: UiText {
                required property var modelData

                width: root.room
                metrics: root.metrics
                wrapMode: Text.Wrap
                maximumLineCount: modelData.lines
                elide: Text.ElideRight
                text: modelData.value
            }
        }
    }
}

pragma ComponentBehavior: Bound

import QtQuick

// What can be done with one thing, in a panel from the left over its screen.
SidePanel {
    id: root

    required property list<int> entries
    // The label of an entry, which is given its place too, and its Phosphor name.
    required property var label
    required property var icon

    Repeater {
        model: root.entries

        delegate: MenuRow {
            required property int index
            required property int modelData

            y: root.list.places[index]?.top ?? 0
            width: root.list.width
            metrics: root.metrics
            text: root.label(modelData, index)
            icon: root.icon(modelData)
            focused: index === root.focusIndex && root.showsFocus
        }
    }
}

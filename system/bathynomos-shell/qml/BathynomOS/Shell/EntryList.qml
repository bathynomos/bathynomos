pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design

// A list of entries that each open a page, which may be long, then a row that
// acts on the list itself. It scrolls by whole rows, the focused one with one
// row of context on each side.
Item {
    id: root

    required property Metrics metrics
    required property int entries
    // Gives the `{ text, value, icon }` of the entry at an index.
    required property var entry
    // The entry whose page is on its way; -1 without one.
    property int busyIndex: -1
    // The label of the last row.
    required property string action
    required property string actionIcon
    // The last row is after the entries.
    required property int focusIndex
    required property bool showsFocus

    readonly property int rows: entries + 1

    implicitHeight: rows * ruler.implicitHeight

    MenuRuler {
        id: ruler

        width: parent.width
        metrics: root.metrics
        icon: root.actionIcon
        opensPage: true
        count: root.entries

        function entry(index: int): var {
            return root.entry(index);
        }
    }

    Flickable {
        id: list

        // Rows for what shows alone: a catalogue may offer thousands of programs.
        readonly property int shown: Math.min(root.rows, lines + 1)
        readonly property int firstRow: Math.max(0, Math.min(root.rows - shown, Math.floor(scroll / ruler.implicitHeight)))
        readonly property int lines: Math.max(1, Math.floor(root.height / ruler.implicitHeight))
        property int firstLine: 0
        property real scroll: firstLine * ruler.implicitHeight

        function followFocus() {
            if (root.focusIndex < 0)
                return;
            const least = Math.min(root.focusIndex + 2, root.rows) - lines;
            const most = Math.min(Math.max(0, root.focusIndex - 1), Math.max(0, root.rows - lines));
            firstLine = Math.min(Math.max(firstLine, least), most);
        }

        width: parent.width
        height: Math.min(lines, root.rows) * ruler.implicitHeight
        clip: true
        interactive: false
        contentHeight: root.rows * ruler.implicitHeight
        contentY: scroll
        onLinesChanged: followFocus()
        Component.onCompleted: followFocus()

        Behavior on scroll {
            enabled: !Motion.reduced

            SpringAnimation {
                spring: Tokens.scrollSpring
                damping: Tokens.scrollDamping
            }
        }

        Repeater {
            model: list.shown

            delegate: MenuRow {
                id: row

                required property int index
                // Each keeps the row that it shows while that does.
                readonly property int place: list.firstRow + ((index - list.firstRow) % list.shown + list.shown) % list.shown
                readonly property bool acts: place >= root.entries
                readonly property bool busy: place === root.busyIndex
                readonly property var entry: acts ? {
                    text: root.action,
                    value: "",
                    icon: root.actionIcon
                } : root.entry(place)

                y: place * height
                width: list.width
                height: ruler.implicitHeight
                metrics: root.metrics
                icon: entry.icon
                text: entry.text
                value: busy ? "" : entry.value
                opensPage: !acts
                focused: root.showsFocus && place === root.focusIndex

                Spinner {
                    anchors.right: parent.right
                    anchors.rightMargin: root.metrics.rowPadding + root.metrics.chevronSize + root.metrics.space2
                    anchors.verticalCenter: parent.verticalCenter
                    visible: row.busy
                    metrics: root.metrics
                }
            }
        }
    }

    ScrollIndicator {
        anchors.left: list.right
        anchors.leftMargin: root.metrics.scrollIndicatorGap
        height: list.height
        metrics: root.metrics
        total: root.rows
        shown: list.lines
        from: list.firstLine
    }

    onFocusIndexChanged: list.followFocus()
    onRowsChanged: list.followFocus()
}

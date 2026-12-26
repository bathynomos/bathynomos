pragma ComponentBehavior: Bound

import QtQuick
import Hearth.Design

// A page that a list opens (`docs/design/templates.md`, T3): its title, what
// tells its subject from its like, then its rows, under the headers of their
// sections, and at the bottom what the focused one is for.
Item {
    id: root

    required property Metrics metrics
    property alias title: title.text
    property alias caption: caption.text
    // An `{ icon, text, value, header, toggles, on, opensPage, readOnly }` for each row;
    // all but the text may be left out. The header is that of the section it begins.
    required property var rows
    // The place of the focused row among those that are not read only; -1 for none.
    required property int focusIndex
    required property bool showsFocus
    property alias description: description.text
    readonly property int focusedPlace: {
        let seen = 0;
        return focusIndex < 0 ? -1 : rows.findIndex(row => !(row.readOnly ?? false) && seen++ === focusIndex);
    }

    UiText {
        id: title

        x: root.metrics.rowPadding
        width: parent.width - 2 * x
        metrics: root.metrics
        textStyle: UiText.Heading
        elide: Text.ElideRight
    }

    UiText {
        id: caption

        anchors.top: title.bottom
        anchors.topMargin: root.metrics.space1
        visible: text !== ""
        x: root.metrics.rowPadding
        width: parent.width - 2 * x
        metrics: root.metrics
        textStyle: UiText.Label
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
    }

    RowList {
        id: list

        anchors.top: caption.visible ? caption.bottom : title.bottom
        anchors.topMargin: root.metrics.space4
        width: parent.width
        height: Math.max(0, (description.text !== "" ? description.y - root.metrics.space4 : parent.height) - y)
        metrics: root.metrics
        focusIndex: root.focusedPlace

        Repeater {
            model: root.rows

            delegate: MenuRow {
                id: row

                required property int index
                required property var modelData
                readonly property string header: modelData.header ?? ""

                gapAbove: index > 0 && header !== "" ? root.metrics.space4 : 0
                headerHeight: header !== "" ? root.metrics.captionLine + root.metrics.space2 : 0
                y: list.places[index]?.top ?? 0
                width: list.width
                metrics: root.metrics
                icon: modelData.icon ?? ""
                text: modelData.text
                textElide: Text.ElideRight
                textLines: value === "" ? 2 : 1
                value: modelData.value ?? ""
                cycles: false
                toggles: modelData.toggles ?? false
                on: modelData.on ?? false
                opensPage: modelData.opensPage ?? false
                focused: index === root.focusedPlace && root.showsFocus

                UiText {
                    x: root.metrics.rowPadding
                    y: -row.headerHeight
                    metrics: root.metrics
                    textStyle: UiText.Caption
                    color: Tokens.textTertiary
                    text: row.header
                }
            }
        }
    }

    UiText {
        id: description

        x: root.metrics.rowPadding
        anchors.bottom: parent.bottom
        width: Math.min(root.metrics.readingWidth, parent.width - 2 * x)
        metrics: root.metrics
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        visible: root.showsFocus
    }
}

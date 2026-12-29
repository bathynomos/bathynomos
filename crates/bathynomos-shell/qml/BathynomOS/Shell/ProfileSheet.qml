pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// A profile and what can be done with it: its name over the rows, beside its avatar.
Item {
    id: root

    required property Metrics metrics
    required property string name
    // The file of its picture.
    required property url picture
    // A `{ icon, text, value, opensPage, header, note, warns }` for each row; all but
    // the icon and the text may be left out. A `header` starts a group, an empty one
    // included; a `note` is under the row, and `warns` when something must be put right.
    required property var rows
    // The place of the focused row; -1 for none.
    required property int focusIndex

    UiText {
        id: title

        x: root.metrics.marginX + root.metrics.rowPadding
        y: root.metrics.contentTop
        width: list.width - 2 * root.metrics.rowPadding
        // On one line, elided text takes the font's own height.
        height: root.metrics.titleLine
        metrics: root.metrics
        textStyle: UiText.Title
        elide: Text.ElideRight
        text: root.name
    }

    RowList {
        id: list

        x: root.metrics.marginX
        y: title.y + title.height + root.metrics.space4
        width: avatar.x - root.metrics.space5 - x
        height: root.metrics.contentBottom - y
        metrics: root.metrics
        focusIndex: root.focusIndex

        Repeater {
            model: root.rows

            delegate: MenuRow {
                id: row

                required property int index
                required property var modelData
                readonly property string header: modelData.header ?? ""
                readonly property bool warns: modelData.warns ?? false

                y: list.topOf(row)
                width: list.width
                gapAbove: modelData.header !== undefined ? root.metrics.space4 : 0
                headerHeight: header !== "" ? root.metrics.captionLine + root.metrics.space2 : 0
                footerHeight: note.visible ? note.height + root.metrics.space3 : 0
                metrics: root.metrics
                icon: modelData.icon
                text: modelData.text
                value: modelData.value ?? ""
                cycles: false
                opensPage: modelData.opensPage ?? false
                focused: index === root.focusIndex

                UiText {
                    x: root.metrics.rowPadding
                    y: -row.headerHeight
                    visible: row.header !== ""
                    metrics: root.metrics
                    textStyle: UiText.Caption
                    color: Tokens.textTertiary
                    text: row.header
                }

                Row {
                    id: note

                    x: root.metrics.rowPadding
                    y: row.height + root.metrics.space2
                    visible: sentence.text !== ""
                    spacing: root.metrics.iconGap

                    Icon {
                        id: warning

                        visible: row.warns
                        size: root.metrics.iconRow
                        name: "warning"
                        color: Tokens.warning
                    }

                    UiText {
                        id: sentence

                        width: row.width - 2 * note.x - (warning.visible ? warning.width + note.spacing : 0)
                        metrics: root.metrics
                        textStyle: UiText.Label
                        color: row.warns ? Tokens.warning : Tokens.textSecondary
                        wrapMode: Text.Wrap
                        text: row.modelData.note ?? ""
                    }
                }
            }
        }
    }

    Avatar {
        id: avatar

        x: root.metrics.narrow ? root.width - root.metrics.marginX - width : root.width / 2 + root.metrics.space5
        y: root.metrics.contentTop
        width: root.metrics.profileAvatar
        metrics: root.metrics
        picture: root.picture
    }
}

pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// Settings > System > About: what the console is, without what it does not
// know, then the pages of the legal information, whose rows alone take focus.
Item {
    id: root

    required property ShellController shell
    required property Metrics metrics
    required property bool showsFocus
    // The focused row of those that open a page; -1 for none.
    required property int focusIndex
    readonly property var facts: [
        {
            label: qsTr("Version"),
            //: %1 is the version of the system, such as "1.0".
            value: shell.consoleVersion !== "" ? qsTr("BathynomOS %1").arg(shell.consoleVersion) : ""
        },
        {
            label: qsTr("Processor"),
            value: shell.processor
        },
        {
            label: qsTr("Memory"),
            //: The console's memory: %1 is a number of gigabytes.
            value: shell.memoryGb > 0 ? qsTr("%1 GB").arg(shell.memoryGb) : ""
        }
    ].filter(row => row.value !== "")

    UiText {
        id: title

        x: root.metrics.rowPadding
        metrics: root.metrics
        textStyle: UiText.Heading
        text: qsTr("About")
    }

    RowList {
        id: rows

        readonly property real headerRoom: root.metrics.captionLine + root.metrics.space2

        anchors.top: title.bottom
        anchors.topMargin: root.metrics.space4
        anchors.bottom: parent.bottom
        width: parent.width
        metrics: root.metrics
        firstFocus: root.facts.length
        focusIndex: root.focusIndex >= 0 ? root.facts.length + root.focusIndex : -1

        Repeater {
            model: [...root.facts, ...[Strings.legalNotices, Strings.licences].map(label => ({
                            label: label,
                            value: ""
                        }))]

            delegate: MenuRow {
                id: row

                required property int index
                required property var modelData

                gapAbove: headerHeight > 0 && index > 0 ? root.metrics.space4 : 0
                headerHeight: index === root.facts.length ? rows.headerRoom : 0
                y: rows.places[index]?.top ?? 0
                width: rows.width
                metrics: root.metrics
                text: modelData.label
                value: modelData.value
                cycles: false
                opensPage: index >= root.facts.length
                focused: index === rows.focusIndex && root.showsFocus

                UiText {
                    visible: row.headerHeight > 0
                    x: root.metrics.rowPadding
                    y: -row.headerHeight
                    metrics: root.metrics
                    textStyle: UiText.Caption
                    color: Tokens.textTertiary
                    text: qsTr("Legal information")
                }
            }
        }
    }
}

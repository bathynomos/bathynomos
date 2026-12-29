pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// What was added to a game since it was imported, under what can be done with its
// previous version.
Item {
    id: root

    required property ShellController shell
    required property Metrics metrics
    // Whether the page has the focus, and its edges answer.
    required property bool active
    readonly property int game: shell.optionsGame
    readonly property var hints: {
        const back = {
            button: HintBar.Back,
            label: qsTr("Back")
        };
        return shell.hasPrevious ? [back,
            {
                button: HintBar.Accept,
                label: qsTr("Choose")
            }
        ] : [back];
    }

    // What a line shows of an addition.
    function entry(index: int): var {
        const addition = shell.additions[index];
        const day = WallClock.day(addition.added, WallClock.today);
        return {
            text: Strings.addition(addition.kind, addition.name),
            //: Of what was added to a game: %1 is its version, and %2 the day, such as "Today" or "18 July 2026".
            value: addition.version !== "" ? qsTr("%1 · %2").arg(addition.version).arg(day) : day
        };
    }

    StageTemplate {
        anchors.fill: parent
        shell: root.shell
        metrics: root.metrics
        active: root.active
        title: qsTr("Updates and add-ons")
        body: root.game >= 0 ? root.shell.titleName(root.game) : ""

        Item {
            id: control

            width: parent.width
            height: parent.height

            Column {
                id: top

                y: root.metrics.stageControlY(control.height, height + list.anchors.topMargin + list.height)
                width: parent.width
                spacing: root.metrics.space4

                Column {
                    width: parent.width
                    visible: root.shell.hasPrevious

                    UiText {
                        x: root.metrics.rowPadding
                        metrics: root.metrics
                        textStyle: UiText.Caption
                        color: Tokens.textTertiary
                        //: Over what can be done with the version that a game had before the last update or add-on.
                        text: qsTr("Previous version")
                    }

                    MenuRow {
                        width: parent.width
                        metrics: root.metrics
                        //: Under "Previous version": gives a game back the files of that version.
                        text: qsTr("Go back to it")
                        value: root.shell.previousVersion
                        cycles: false
                        focused: root.active && root.shell.previousFocus === 0
                    }

                    MenuRow {
                        width: parent.width
                        metrics: root.metrics
                        //: Under "Previous version", which it deletes: it frees the size beside it.
                        text: qsTr("Delete it")
                        value: Strings.size(root.shell.previousBytes)
                        cycles: false
                        focused: root.active && root.shell.previousFocus === 1
                    }
                }

                UiText {
                    x: root.metrics.rowPadding
                    visible: list.count > 0
                    metrics: root.metrics
                    textStyle: UiText.Caption
                    color: Tokens.textTertiary
                    //: Over the list of the updates and add-ons of a game.
                    text: qsTr("Added to the game")
                }
            }

            MenuRuler {
                id: ruler

                width: parent.width
                metrics: root.metrics
                cycles: false
                count: list.count

                function entry(index: int): var {
                    return root.entry(index);
                }
            }

            ListView {
                id: list

                // Whole rows only.
                readonly property int lines: Math.max(1, Math.floor((control.height - top.height - anchors.topMargin) / ruler.implicitHeight))

                anchors.top: top.bottom
                anchors.topMargin: root.metrics.space2
                width: parent.width
                height: Math.min(count, lines) * ruler.implicitHeight
                clip: true
                interactive: false
                model: root.shell.additions.length
                contentY: root.shell.additionsFirstLine * ruler.implicitHeight
                onLinesChanged: root.shell.setAdditionLines(lines)
                Component.onCompleted: root.shell.setAdditionLines(lines)

                delegate: MenuRow {
                    required property int index
                    readonly property var entry: root.entry(index)

                    width: list.width
                    height: ruler.implicitHeight
                    metrics: root.metrics
                    text: entry.text
                    value: entry.value
                    cycles: false
                }
            }

            ScrollIndicator {
                anchors.left: list.right
                anchors.leftMargin: root.metrics.scrollIndicatorGap
                y: list.y
                height: list.height
                metrics: root.metrics
                total: list.count
                shown: list.lines
                from: root.shell.additionsFirstLine
            }
        }
    }
}

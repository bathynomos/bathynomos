pragma ComponentBehavior: Bound

import QtQuick
import Hearth.Design
import Hearth.Shell

// What was found on a drive, the system software then the games, each with a
// toggle, under the button that copies what is chosen. The list scrolls by
// whole rows, the focused one with one row of context on each side.
Item {
    id: root

    required property Metrics metrics
    required property ShellController shell
    required property bool showsFocus

    readonly property string refusal: shell.importSelected === 0 && !shell.importSelectedSoftware ? qsTr("Nothing is included") : shell.importFits ? "" : qsTr("Not enough space")
    readonly property real headerHeight: header.height
    readonly property real contentLength: headerHeight + shell.importFound * ruler.implicitHeight

    // Once the heights it depends on have all changed.
    onContentLengthChanged: Qt.callLater(list.followFocus)

    // What a row shows of what a scan found, with the rows `included`.
    function entry(scan, included, index) {
        if (scan <= 0)
            return {
                text: "",
                value: ""
            };
        if (shell.foundSoftware(index))
            return {
                text: Strings.platform(shell.foundSystem(index)),
                value: Strings.systemSoftware + " · " + value(index)
            };
        return {
            text: shell.foundTitle(index),
            value: value(index)
        };
    }

    function value(index) {
        if (shell.foundOnConsole(index))
            return Strings.alreadyThere;
        if (!shell.foundRuns(index))
            return qsTr("Can't run on this console");
        return shell.foundLacksSoftware(index) ? Strings.lacksSoftware : Strings.size(shell.foundBytes(index));
    }

    MenuRuler {
        id: ruler

        width: parent.width
        metrics: root.metrics
        leadingWidth: root.metrics.rowArt
        toggles: true
        count: root.shell.importFound

        // Read again when another scan replaces this one.
        readonly property int scan: root.shell.importScan

        function entry(index: int): var {
            return root.entry(scan, root.shell.importIncluded, index);
        }
    }

    Flickable {
        id: list

        // Where the scroll settles.
        property real target: 0
        property real scroll: target
        readonly property real rowHeight: ruler.implicitHeight
        // Rows for what shows alone: a drive may hold thousands of games.
        readonly property int rows: Math.min(root.shell.importFound, Math.ceil(height / rowHeight) + 1)
        readonly property int firstRow: Math.max(0, Math.min(root.shell.importFound - rows, Math.floor((scroll - root.headerHeight) / rowHeight)))

        function followFocus() {
            const focus = root.shell.importFocus;
            const row = rowHeight;
            const top = focus <= 0 ? 0 : root.headerHeight + (focus - 1) * row;
            const bottom = focus < 0 ? 0 : Math.min(root.contentLength, root.headerHeight + (focus + 2) * row);
            target = Math.max(0, Math.min(Math.max(target, bottom - height), top, root.contentLength - height));
        }

        anchors.verticalCenter: parent.verticalCenter
        width: parent.width
        height: Math.min(parent.height, root.contentLength)
        clip: true
        interactive: false
        contentHeight: root.contentLength
        contentY: scroll
        onHeightChanged: followFocus()
        Component.onCompleted: followFocus()

        Item {
            id: header

            width: list.width
            height: button.height + (reason.visible ? reason.height : 0) + root.metrics.space4 + section.height + root.metrics.space2

            PillButton {
                id: button

                minWidth: root.metrics.buttonStackWidth
                width: Math.min(implicitWidth, parent.width)
                metrics: root.metrics
                held: root.refusal !== ""
                focused: root.showsFocus && root.shell.importFocus < 0
                //: %1 is the size of the games, such as "1.3 GB".
                text: root.shell.importSelected > 0 ? qsTr("Import %Ln games · %1", "", root.shell.importSelected).arg(Strings.size(root.shell.importSelectedBytes)) : root.shell.importSelectedSoftware ? Strings.importSoftware : qsTr("Import games")
            }

            UiText {
                id: reason

                anchors.top: button.bottom
                x: root.metrics.rowPadding
                visible: root.refusal !== ""
                metrics: root.metrics
                textStyle: UiText.Label
                color: Tokens.textSecondary
                text: root.refusal
            }

            UiText {
                id: section

                anchors.bottom: parent.bottom
                anchors.bottomMargin: root.metrics.space2
                x: root.metrics.rowPadding
                metrics: root.metrics
                textStyle: UiText.Caption
                color: Tokens.textTertiary
                text: qsTr("On the drive")
            }
        }

        Behavior on scroll {
            enabled: !Motion.reduced

            SpringAnimation {
                spring: Tokens.scrollSpring
                damping: Tokens.scrollDamping
            }
        }

        Repeater {
            model: list.rows

            delegate: MenuRow {
                id: row

                required property int index
                // Each delegate keeps what it shows while that shows.
                readonly property int found: list.firstRow + ((index - list.firstRow) % list.rows + list.rows) % list.rows
                // Read again when another scan replaces this one.
                readonly property int scan: root.shell.importScan
                readonly property var entry: root.entry(scan, root.shell.importIncluded, found)

                y: root.headerHeight + found * height
                width: list.width
                height: list.rowHeight
                metrics: root.metrics
                leadingWidth: root.metrics.rowArt
                text: entry.text
                value: entry.value
                toggles: true
                on: root.shell.importIncluded[found] ?? false
                focused: root.showsFocus && found === root.shell.importFocus

                GameTile {
                    x: root.metrics.rowPadding
                    anchors.verticalCenter: parent.verticalCenter
                    width: root.metrics.rowArt
                    height: root.metrics.rowArt
                    radius: root.metrics.radiusSmall
                    metrics: root.metrics
                    name: row.text
                    icon: row.scan > 0 && root.shell.foundSoftware(row.found) ? "gear-six" : ""
                    cover: row.scan > 0 && root.shell.foundHasCover(row.found) ? `image://drive/${row.scan}/${row.found}` : ""
                    // A cover on a drive is read to fill this size, not to fit in it.
                    coverSize: width
                    showsTitle: false
                }
            }
        }
    }

    Rectangle {
        anchors.bottom: list.bottom
        width: parent.width
        height: root.metrics.hintFade
        visible: list.scroll + list.height < root.contentLength - 1
        gradient: Gradient {
            GradientStop {
                position: 0
                color: Qt.alpha(Tokens.bgBase, 0)
            }
            GradientStop {
                position: 1
                color: Tokens.bgBase
            }
        }
    }

    ScrollIndicator {
        anchors.left: list.right
        anchors.leftMargin: root.metrics.space4
        y: list.y
        height: list.height
        metrics: root.metrics
        total: root.contentLength
        shown: list.height
        from: list.scroll
    }

    Connections {
        target: root.shell

        function onImportChanged() {
            list.followFocus();
        }
    }
}

pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// A game that the other devices have with other discs or updates: the player says which one to
// bring.
DialogTemplate {
    id: root

    readonly property var game: shell.elsewhereOpened
    readonly property list<var> versions: game.versions ?? []

    shown: shell.elsewhereVersionsOpen
    spacing: metrics.narrow ? metrics.space3 : metrics.space5
    hints: [
        {
            button: HintBar.Back,
            label: Strings.cancel
        },
        {
            button: HintBar.Accept,
            label: qsTr("Choose")
        }
    ]

    DialogHeader {
        id: header

        width: parent.width
        metrics: root.metrics
        title: qsTr("Which version do you want?")

        GameTile {
            width: root.metrics.dialogArt
            height: width
            radius: root.metrics.radiusMedium
            metrics: root.metrics
            name: root.game.name ?? ""
            cover: root.game.cover ?? ""
            showsTitle: false
        }
    }

    Item {
        readonly property real room: root.maxContentHeight - header.height - root.spacing
        readonly property real rowHeight: list.items[0]?.height ?? root.metrics.rowHeight

        width: parent.width
        height: Math.min(list.contentHeight, Math.floor(room / rowHeight) * rowHeight)

        RowList {
            id: list

            anchors.fill: parent
            metrics: root.metrics
            focusIndex: root.shell.elsewhereVersionFocus

            Repeater {
                model: root.versions

                delegate: ChoiceRow {
                    required property int index
                    required property var modelData

                    y: list.places[index]?.top ?? 0
                    width: list.width
                    metrics: root.metrics
                    text: Strings.holder(modelData.holder)
                    //: What tells a version of a game from another: %1 is the day it was added to its console, and %2 its size.
                    detail: qsTr("Added: %1 · %2").arg(WallClock.day(modelData.added, WallClock.today)).arg(Strings.size(modelData.size))
                    focused: index === root.shell.elsewhereVersionFocus && root.active
                }
            }
        }

        ScrollIndicator {
            anchors.left: parent.right
            anchors.leftMargin: root.metrics.space3
            height: parent.height
            metrics: root.metrics
            total: list.contentHeight
            shown: list.height
            from: list.scroll
        }
    }
}

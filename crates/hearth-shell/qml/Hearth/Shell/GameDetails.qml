pragma ComponentBehavior: Bound

import QtQuick
import Hearth.Design
import Hearth.Shell

// What the console knows of one game, the import of what it lacks and its
// removal, beside its art.
Item {
    id: root

    required property ShellController shell
    required property Metrics metrics
    // Whether the page has the focus, and its edges answer.
    required property bool active
    readonly property int game: shell.optionsGame
    readonly property string gameName: game >= 0 ? shell.titleName(game) : ""
    readonly property var title: shell.optionTitle
    readonly property bool played: title.lastPlayed !== undefined
    // The height that the rows, and what is under the name, leave to it.
    readonly property real nameRoom: metrics.contentBottom - metrics.contentTop - metrics.space4 - rows.height - (lacking.visible ? lacking.height + metrics.space4 : 0) - (remove.visible ? remove.height + metrics.space4 : 0) - (slow.visible ? slow.height + metrics.space1 : 0)
    readonly property int nameLines: Math.max(1, Math.min(3, Math.floor(nameRoom / metrics.titleLine)))
    readonly property bool removable: shell.optionEntries.includes(Shell.RemoveOption)
    readonly property bool lacksSoftware: shell.lackingGames.includes(game)
    readonly property var hints: {
        const back = {
            button: HintBar.Back,
            label: qsTr("Back")
        };
        return removable || lacksSoftware ? [back,
            {
                button: HintBar.Accept,
                label: qsTr("Choose")
            }
        ] : [back];
    }

    transform: Nudge {
        id: nudge

        metrics: root.metrics
    }

    Column {
        x: root.metrics.marginX
        y: root.metrics.contentTop
        width: root.width / 2 - x
        spacing: root.metrics.space4

        Column {
            x: root.metrics.rowPadding
            width: parent.width - 2 * x
            spacing: root.metrics.space1

            UiText {
                width: parent.width
                metrics: root.metrics
                textStyle: UiText.Title
                wrapMode: Text.Wrap
                maximumLineCount: root.nameLines
                elide: Text.ElideRight
                text: root.gameName
            }

            UiText {
                id: slow

                width: parent.width
                visible: root.title.slow === true && !root.lacksSoftware
                metrics: root.metrics
                color: Tokens.textSecondary
                wrapMode: Text.Wrap
                text: qsTr("Runs slower than it should on this console")
            }
        }

        Column {
            id: rows

            width: parent.width

            Repeater {
                // A game that cannot start says why in the room of its history.
                model: root.game < 0 ? [] : [
                    {
                        label: qsTr("Original platform"),
                        value: Strings.platform(root.title.system)
                    },
                    {
                        label: qsTr("Play time"),
                        value: root.lacksSoftware ? "" : root.played ? Strings.duration(root.title.playSeconds) : qsTr("Never played")
                    },
                    {
                        label: qsTr("Last played"),
                        //: %1 is a day, such as "Today" or "18 July 2026", and %2 a time, such as "20:15".
                        value: root.played && !root.lacksSoftware ? qsTr("%1, %2").arg(WallClock.day(root.title.lastPlayed, WallClock.today)).arg(WallClock.timeOf(root.title.lastPlayed)) : ""
                    },
                    {
                        //: Above the day a game was added to the console.
                        label: qsTr("Added"),
                        value: root.lacksSoftware ? "" : WallClock.day(root.title.added, WallClock.today)
                    },
                    {
                        //: Above the space a game takes on the console.
                        label: qsTr("Size"),
                        value: Strings.size(root.title.size)
                    }
                ].filter(row => row.value !== "")

                delegate: MenuRow {
                    required property var modelData

                    width: rows.width
                    metrics: root.metrics
                    text: modelData.label
                    value: modelData.value
                }
            }
        }

        Column {
            id: lacking

            visible: root.lacksSoftware
            width: parent.width
            spacing: root.metrics.space2

            UiText {
                x: root.metrics.rowPadding
                width: parent.width - 2 * x
                metrics: root.metrics
                wrapMode: Text.Wrap
                text: Strings.needsSoftware(root.title.system)
            }

            MenuRow {
                width: parent.width
                metrics: root.metrics
                text: qsTr("Import")
                value: qsTr("USB drive")
                icon: "usb"
                opensPage: true
                focused: root.active && root.shell.detailsFocus === Shell.DetailsImport
            }
        }

        MenuRow {
            id: remove

            visible: root.removable
            width: parent.width
            metrics: root.metrics
            text: qsTr("Remove game")
            icon: "trash"
            focused: root.active && root.shell.detailsFocus === Shell.DetailsRemove
        }
    }

    GameArt {
        shell: root.shell
        metrics: root.metrics
        showsTitle: false
    }

    Connections {
        target: root.shell
        enabled: root.active

        function onBoundaryReached(direction) {
            nudge.play(direction);
        }
    }
}

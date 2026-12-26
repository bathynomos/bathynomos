pragma ComponentBehavior: Bound

import QtQuick
import Hearth.Design
import Hearth.Shell

// What the console knows of one game or app, and what the player does with it, beside its art.
Item {
    id: root

    required property ShellController shell
    required property Metrics metrics
    // Whether the page has the focus, and its edges answer.
    required property bool active
    readonly property int game: shell.optionsGame
    readonly property string gameName: game >= 0 ? shell.titleName(game) : ""
    readonly property var title: shell.optionTitle
    readonly property bool app: shell.titleIsApp(game)
    readonly property bool played: title.lastPlayed !== undefined
    // The height that the rows, and what is under the name, leave to it.
    readonly property real nameRoom: metrics.contentBottom - metrics.contentTop - metrics.space4 - rows.contentHeight - (slow.visible ? slow.height + metrics.space1 : 0)
    readonly property int nameLines: Math.max(1, Math.min(3, Math.floor(nameRoom / metrics.titleLine)))
    readonly property list<var> facts: game < 0 ? [] : [
        title.program ? {
            //: Above who offers a game or an app: "Hearth", "USB drive", or the name of a catalogue.
            label: qsTr("Origin"),
            value: origin()
        } : {
            label: qsTr("Original platform"),
            value: Strings.platform(title.system)
        },
        {
            label: qsTr("Play time"),
            value: app ? "" : played ? Strings.duration(title.playSeconds) : qsTr("Never played")
        },
        {
            label: app ? qsTr("Last opened") : qsTr("Last played"),
            value: played ? Strings.moment(title.lastPlayed) : ""
        },
        {
            //: Above the day a game or an app was added to the console.
            label: qsTr("Added"),
            value: WallClock.day(title.added, WallClock.today)
        },
        {
            //: Above the space a game or an app takes on the console.
            label: qsTr("Size"),
            value: Strings.size(title.size)
        }
    ].filter(row => row.value !== "")
    readonly property var hints: {
        const back = {
            button: HintBar.Back,
            label: qsTr("Back")
        };
        return shell.detailsRows.length > 0 ? [back,
            {
                button: HintBar.Accept,
                label: qsTr("Choose")
            }
        ] : [back];
    }

    // Where the recipe of a program came from.
    function origin(): string {
        if (title.hearths)
            return "Hearth";
        return title.catalogue === "" ? qsTr("USB drive") : title.catalogue;
    }

    function action(row: int): var {
        switch (row) {
        case Shell.EarlierSavesRow:
            return {
                label: Strings.earlierSaves,
                opensPage: true
            };
        case Shell.SendGameRow:
            return shell.receivers.length === 1 ? {
                //: What A does with a game: %1 is the name of the only console or home server that can receive it.
                label: qsTr("Send to %1").arg(shell.receivers[0].name)
            } : {
                label: Strings.sendToDevice,
                opensPage: true
            };
        default:
            return {
                label: app ? qsTr("Remove app") : qsTr("Remove game"),
                icon: "trash"
            };
        }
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
                visible: root.title.slow === true
                metrics: root.metrics
                color: Tokens.textSecondary
                wrapMode: Text.Wrap
                text: qsTr("Runs slower than it should on this console")
            }
        }

        RowList {
            id: rows

            width: parent.width
            height: Math.min(contentHeight, root.metrics.contentBottom - parent.y - y)
            metrics: root.metrics
            // On the first action, as many of the facts as fit stay in view.
            focusIndex: root.shell.detailsFocus < 0 ? -1 : root.facts.length + root.shell.detailsFocus - (root.shell.detailsFocus === 0 ? 1 : 0)

            Repeater {
                model: root.facts.concat(root.shell.detailsRows.map(root.action))

                delegate: MenuRow {
                    required property int index
                    required property var modelData

                    gapAbove: index === root.facts.length ? root.metrics.space4 : 0
                    y: rows.places[index]?.top ?? 0
                    width: rows.width
                    metrics: root.metrics
                    text: modelData.label
                    textLines: 2
                    value: modelData.value ?? ""
                    // The name of a catalogue can be longer than the page has room for.
                    valueLines: 1
                    icon: modelData.icon ?? ""
                    opensPage: modelData.opensPage ?? false
                    focused: root.active && index === root.facts.length + root.shell.detailsFocus
                }
            }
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

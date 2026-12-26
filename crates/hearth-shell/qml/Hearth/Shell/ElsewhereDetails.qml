import QtQuick
import Hearth.Design
import Hearth.Shell

// What is known of a game of another device, and its versions to bring here, beside its art
// (`docs/design/templates.md`, T3).
Item {
    id: root

    required property ShellController shell
    required property Metrics metrics
    required property bool showsFocus
    // Whether the page has the focus, and its edges answer.
    required property bool active
    readonly property var game: shell.elsewhereDetails
    readonly property bool hasGame: game.name !== undefined
    readonly property string cannotRun: hasGame ? Strings.cannotRunElsewhere(game) : ""
    readonly property list<var> versions: game.versions ?? []
    readonly property var version: versions[shell.elsewhereVersionFocus]
    readonly property var hints: {
        const back = {
            button: HintBar.Back,
            label: qsTr("Back")
        };
        return version ? [back,
            {
                button: HintBar.Accept,
                label: qsTr("Choose")
            }
        ] : [back];
    }

    // One is told by what A does, and several by what differs.
    function versionRow(version: var, index: int): var {
        if (versions.length === 1)
            return {
                icon: "download-simple",
                text: Strings.getVersion(version.standing)
            };
        return {
            //: Above the versions of a game, with other discs or updates.
            header: index === 0 ? qsTr("Versions") : "",
            text: Strings.holder(version.holder),
            value: `${WallClock.day(version.added, WallClock.today)} · ${Strings.size(version.size)}`,
            readOnly: cannotRun !== ""
        };
    }

    transform: Nudge {
        id: nudge

        metrics: root.metrics
    }

    RowsPage {
        x: root.metrics.marginX
        y: root.metrics.contentTop
        width: root.width / 2 - x
        height: root.metrics.contentBottom - y
        metrics: root.metrics
        title: root.game.name ?? ""
        caption: root.cannotRun
        rows: !root.hasGame ? [] : [
            {
                text: qsTr("Original platform"),
                value: Strings.platform(root.game.platform)
            },
            {
                text: qsTr("Play time"),
                value: root.game.playSeconds === undefined ? qsTr("Never played") : Strings.duration(root.game.playSeconds)
            },
            {
                text: qsTr("Last played"),
                value: root.game.lastPlayed === undefined ? "" : `${WallClock.day(root.game.lastPlayed, WallClock.today)} · ${root.game.playedOn}`
            },
            ...(root.versions.length > 1 ? [] : [
                    {
                        text: qsTr("Size"),
                        value: Strings.size(root.game.size)
                    },
                    {
                        //: Beside the name of the console or home server that has a game.
                        text: qsTr("Device"),
                        value: root.game.holder.on ? root.game.holder.name : Strings.off(root.game.holder)
                    }
                ])].filter(row => row.value !== "").map(row => Object.assign({
                    readOnly: true
                }, row)).concat(root.cannotRun !== "" && root.versions.length === 1 ? [] : root.versions.map(root.versionRow))
        focusIndex: root.shell.elsewhereVersionFocus
        showsFocus: root.showsFocus
    }

    GameArt {
        shell: root.shell
        metrics: root.metrics
        name: root.game.name ?? ""
        cover: root.game.cover ?? ""
        away: false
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

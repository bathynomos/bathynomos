import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// A game that another device has: its cover, what is known of it, and what brings it here.
Item {
    id: root

    required property ShellController shell
    required property Metrics metrics
    // Whether the page has the focus, and its edges answer.
    required property bool active
    readonly property var game: shell.elsewhereOpened
    readonly property bool hasGame: game.name !== undefined
    readonly property string cannotRun: hasGame ? Strings.cannotRunElsewhere(game) : ""
    // Empty for a game that cannot come.
    readonly property string action: hasGame && cannotRun === "" ? Strings.getElsewhere(game) : ""
    readonly property var hints: {
        const back = {
            button: HintBar.Back,
            label: qsTr("Back")
        };
        return action === "" ? [back] : [back,
            {
                button: HintBar.Accept,
                label: action
            }
        ];
    }

    function facts(): list<string> {
        if (!hasGame)
            return [];
        const what = [Strings.platform(game.system, game.systemName), Strings.size(game.size)].filter(fact => fact !== "").join(" · ");
        const coming = game.transfer === undefined ? "" : Strings.transferState(game.transfer);
        const played = game.lastPlayed === undefined ? qsTr("Never played") : `${Strings.startedOn(game.playedOn, game.lastPlayed)} · ${Strings.duration(game.playSeconds)}`;
        return [cannotRun !== "" ? cannotRun : coming, played, Strings.holder(game.holder), what].filter(fact => fact !== "");
    }

    ItemPage {
        id: item

        anchors.fill: parent
        metrics: root.metrics
        name: root.game.name ?? ""
        cover: root.game.cover ?? ""
        facts: root.facts()
        action: root.action
        icon: root.game.standing === Shell.GameComing ? "caret-right" : "download-simple"
        others: []
        focusIndex: root.active ? 0 : -1
    }

    Connections {
        target: root.shell
        enabled: root.active

        function onBoundaryReached(direction) {
            item.nudge(direction);
        }
    }
}

pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// "All my games", over the page "Add": the games that the other devices of the home have. Rows
// of a few of them (`docs/design/templates.md`, T10), then all of them as a grid (T2).
Item {
    id: root

    required property ShellController shell
    required property Metrics metrics
    // Whether the focused element is drawn focused.
    required property bool showsFocus
    // The left edge of the hints, whose line the name of the focused game is on.
    required property real hintsLeft
    // Whether the page has the focus, and its edges answer.
    property bool active: false

    // Converted once for all the tiles: a home may have hundreds of games.
    readonly property var games: shell.elsewhereGames
    readonly property var marks: shell.elsewhereMarks
    readonly property var game: shell.elsewhereGame
    readonly property list<int> order: shell.elsewhereOrder
    readonly property var rows: shell.elsewhereRows
    readonly property bool showsRows: shell.elsewhereTab === Shell.SelectionTab
    readonly property bool hasGames: games.length > 0
    readonly property bool hasGame: game.name !== undefined
    // The last tile of a row has the focus.
    readonly property bool leadsToAll: showsRows && hasGames && !hasGame
    readonly property var hints: {
        const back = {
            button: HintBar.Back,
            label: qsTr("Back")
        };
        const accept = label => ({
                    button: HintBar.Accept,
                    label
                });
        if (hasGame)
            return [
                {
                    button: HintBar.Menu,
                    label: qsTr("Options")
                },
                back, accept(Strings.getElsewhere(game))];
        return leadsToAll || shell.elsewhereAlone ? [back, accept(qsTr("Open"))] : [back];
    }

    function rowName(row: int): string {
        switch (row) {
        case Shell.GamesToContinue:
            //: A row of games that the player started on another console.
            return qsTr("Continue");
        case Shell.GamesNeverPlayed:
            return qsTr("Never played");
        default:
            return qsTr("Recently added");
        }
    }

    // What tells the focused game, beside its name.
    function facts(): string {
        if (!hasGame)
            return "";
        const cannotRun = Strings.cannotRunElsewhere(game);
        if (cannotRun !== "")
            return cannotRun;
        if (game.standing === Shell.GameComing)
            return Strings.transferState(game.transfer ?? {
                state: Shell.TransferWaiting
            });
        const started = showsRows && game.lastPlayed !== undefined;
        return [
            ...(started ? [Strings.startedOn(game.playedOn, game.lastPlayed), Strings.duration(game.playSeconds)] : []),
            // The mark on the tile tells it of a game that was started.
            ...(started && game.holder.on ? [] : [Strings.holder(game.holder)]), Strings.size(game.size)].join(" · ");
    }

    Tabs {
        id: tabs

        visible: root.hasGames
        x: root.metrics.marginX
        y: root.metrics.tabBarTop
        width: parent.width - 2 * x - (sorting.visible ? sorting.width + root.metrics.space5 : 0)
        shell: root.shell
        metrics: root.metrics
        labels: [
            //: The first tab of "All my games": a few games to start with.
            qsTr("Selection"), qsTr("All", "games"),
            //: The games of the devices that are on now.
            qsTr("Available now")]
        current: root.shell.elsewhereTab
    }

    SortingHint {
        id: sorting

        visible: root.hasGames && !root.showsRows && root.shell.buttonLabels !== Controller.Remote
        anchors.right: parent.right
        anchors.rightMargin: root.metrics.marginX
        y: tabs.y + (tabs.height - height) / 2
        shell: root.shell
        metrics: root.metrics
    }

    Item {
        anchors.fill: parent
        visible: root.showsRows && root.hasGames

        UiText {
            id: name

            x: root.metrics.marginX
            y: root.metrics.tabbedContentTop
            width: parent.width - 2 * x
            metrics: root.metrics
            textStyle: UiText.Display
            elide: Text.ElideRight
            //: The last tile of a row of games: opens all of them.
            text: root.leadsToAll ? qsTr("See all") : root.game.name ?? ""
        }

        UiText {
            id: facts

            anchors.top: name.bottom
            anchors.topMargin: root.metrics.space2
            x: root.metrics.marginX
            width: parent.width - 2 * x
            height: root.metrics.labelLine
            metrics: root.metrics
            textStyle: UiText.Label
            color: Tokens.textSecondary
            elide: Text.ElideRight
            text: root.facts()
        }

        Flickable {
            id: viewport

            // The first row shows whole under its name.
            readonly property real largeTile: Math.min(root.metrics.homeTile, height - root.metrics.labelLine - 2 * root.metrics.space4)
            // The row with the focus comes to the top.
            property real scroll: {
                // The rows get their places after they are made.
                void column.height;
                return list.itemAt(root.shell.elsewhereRow)?.y ?? 0;
            }

            anchors.top: facts.bottom
            anchors.topMargin: root.metrics.space5
            width: parent.width
            height: root.metrics.contentBottom - y
            clip: true
            interactive: false
            // The last row comes to the top as well.
            contentHeight: Math.max(column.height, scroll + height)
            contentY: scroll
            transform: Nudge {
                id: nudge

                metrics: root.metrics
            }

            Behavior on scroll {
                enabled: !Motion.reduced

                SpringAnimation {
                    spring: Tokens.scrollSpring
                    damping: Tokens.scrollDamping
                }
            }

            Column {
                id: column

                width: viewport.width
                spacing: root.metrics.space6

                Repeater {
                    id: list

                    model: root.rows.length

                    delegate: Column {
                        id: row

                        required property int index
                        readonly property var shown: root.rows[index] ?? ({})
                        readonly property bool hasFocus: root.showsFocus && index === root.shell.elsewhereRow

                        width: column.width
                        spacing: root.metrics.space4
                        z: hasFocus ? 1 : 0

                        UiText {
                            x: root.metrics.marginX
                            height: root.metrics.labelLine
                            metrics: root.metrics
                            textStyle: UiText.Label
                            text: root.rowName(row.shown.row ?? Shell.GamesToContinue)
                        }

                        TileStrip {
                            id: tiles

                            width: parent.width
                            metrics: root.metrics
                            tile: row.index === 0 ? viewport.largeTile : root.metrics.libraryTile
                            focusIndex: root.shell.elsewhereRowFocuses[row.index] ?? 0
                            model: (row.shown.count ?? 0) + 1

                            delegate: ElsewhereTile {
                                required property int index
                                readonly property int place: index < row.shown.count ? root.order[row.shown.first + index] ?? -1 : -1

                                z: focused ? 1 : 0
                                width: tiles.tile
                                height: tiles.tile
                                metrics: root.metrics
                                game: root.games[place]
                                mark: root.marks[place]
                                total: row.shown.total ?? 0
                                titleStyle: row.index === 0 ? UiText.Heading : UiText.Label
                                focused: row.hasFocus && index === tiles.focusIndex
                            }
                        }
                    }
                }
            }
        }

        Rectangle {
            anchors.bottom: viewport.bottom
            width: parent.width
            height: root.metrics.hintFade
            visible: column.height - viewport.scroll > viewport.height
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
    }

    TileGrid {
        id: grid

        anchors.fill: parent
        visible: !root.showsRows && root.order.length > 0
        shell: root.shell
        metrics: root.metrics
        hintsLeft: root.hintsLeft
        focusIndex: Math.max(0, root.shell.elsewhereFocus)
        name: root.game.name ?? ""
        facts: root.facts()
        tabbed: true
        active: root.active && visible
        model: root.showsRows ? 0 : root.order.length

        delegate: Item {
            id: cell

            required property int index
            readonly property int place: root.order[index] ?? -1

            z: tile.focused ? 1 : 0
            width: grid.cellWidth
            height: grid.cellHeight

            ElsewhereTile {
                id: tile

                width: grid.tile
                height: grid.tile
                metrics: root.metrics
                game: root.games[cell.place]
                mark: root.marks[cell.place]
                focused: root.showsFocus && cell.index === root.shell.elsewhereFocus
            }
        }
    }

    UiText {
        visible: root.hasGames && !root.showsRows && root.order.length === 0 && root.shell.elsewhereFiltered
        x: root.metrics.marginX
        y: grid.firstTop
        width: parent.width - 2 * x
        metrics: root.metrics
        wrapMode: Text.Wrap
        text: Strings.noneMatches
    }

    StageTemplate {
        readonly property bool noneIsOn: root.hasGames && !root.showsRows && root.order.length === 0 && !root.shell.elsewhereFiltered

        anchors.fill: parent
        visible: !root.hasGames || noneIsOn
        shell: root.shell
        metrics: root.metrics
        active: root.active && visible
        icon: noneIsOn ? "power" : root.shell.elsewhereAlone ? "devices" : "game-controller"
        title: {
            if (noneIsOn)
                //: None of the consoles that share their games is.
                return qsTr("No console is on");
            return root.shell.elsewhereAlone ? qsTr("No other console yet") : qsTr("Nothing to download");
        }
        body: {
            if (noneIsOn)
                return qsTr("The games of your other consoles show here while they are on.");
            return root.shell.elsewhereAlone ? qsTr("Add another console of yours to download its games here.") : qsTr("The games that your other devices have and this console doesn't show here.");
        }
        action: root.shell.elsewhereAlone ? qsTr("My devices") : ""
        actionFocused: root.showsFocus
    }

    Connections {
        target: root.shell
        enabled: root.active && root.showsRows && root.hasGames

        function onBoundaryReached(direction) {
            nudge.play(direction);
        }
    }

    Connections {
        target: root.shell

        function onElsewhereOrderChanged() {
            grid.followFocus();
        }
    }
}

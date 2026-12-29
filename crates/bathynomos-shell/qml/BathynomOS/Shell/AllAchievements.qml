pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// The achievements that a profile has in all its games, wherever they come from: a row
// for all of them and one for each game, and, where there is room, more about the
// focused one beside them.
Item {
    id: root

    required property ShellController shell
    required property Metrics metrics
    // Whether the focused row is drawn focused.
    required property bool showsFocus
    // Whether the page has the focus, and its edges answer.
    property bool active: false
    readonly property var counts: shell.achievementCounts
    // Converted once for all the rows: there may be thousands.
    readonly property var games: shell.achievementGames
    readonly property bool empty: shell.achievementsKnown && games.length === 0
    readonly property bool canSignIn: empty && shell.achievementsAccount === ""
    // Whether something shows that can have the focus.
    readonly property bool holdsFocus: canSignIn || shell.achievementsKnown && !empty
    // The focused game; null for all of them.
    readonly property var game: games[shell.achievementsFocus - 1] ?? null
    readonly property string aside: games.length > 0 ? Strings.gameCount(games.length) : ""
    readonly property var hints: {
        const back = {
            button: HintBar.Back,
            label: qsTr("Back")
        };
        return game === null && !canSignIn ? [back] : [back,
            {
                button: HintBar.Accept,
                label: canSignIn ? qsTr("Open") : qsTr("Choose")
            }
        ];
    }
    readonly property real half: (width - metrics.space6) / 2 - metrics.marginX
    // Whether the rows have the page for themselves.
    readonly property bool alone: metrics.narrow || half < metrics.rowColumn
    readonly property real inset: alone ? metrics.rowPadding : metrics.space2
    readonly property real columnWidth: alone ? width - 2 * metrics.marginX : half

    function share(counts): real {
        return counts.total > 0 ? counts.unlocked / counts.total : 0;
    }

    function finished(count: int): string {
        //: The games in which the player unlocked every achievement.
        return qsTr("%Ln games completed", "", count);
    }

    EvenList {
        id: list

        x: root.metrics.marginX - root.inset
        y: root.metrics.contentTop
        width: root.columnWidth + (root.alone ? 2 : 1) * root.inset
        maxHeight: root.metrics.contentBottom - y
        visible: root.shell.achievementsKnown && !root.empty
        metrics: root.metrics
        count: root.games.length + 1
        rowHeight: ruler.implicitHeight
        focusIndex: root.shell.achievementsFocus
        transform: Nudge {
            id: push

            metrics: root.metrics
        }

        ProgressRow {
            id: ruler

            visible: false
            place: 0
        }

        Repeater {
            model: list.made

            delegate: ProgressRow {
                required property int index

                place: list.placeOf(index)
            }
        }
    }

    component ProgressRow: RowFrame {
        id: row

        // 0 for all the games.
        required property int place
        readonly property var game: root.games[place - 1] ?? null

        y: place * height
        width: list.width
        metrics: root.metrics
        leadingWidth: root.metrics.rowArt
        textHeight: lines.implicitHeight
        focused: root.showsFocus && place === root.shell.achievementsFocus

        GamePicture {
            x: root.metrics.rowPadding
            anchors.verticalCenter: parent.verticalCenter
            width: root.metrics.rowArt
            radius: root.metrics.radiusSmall
            visible: row.game !== null
            metrics: root.metrics
            shell: root.shell
            game: row.game?.game ?? -1
        }

        Icon {
            x: root.metrics.rowPadding + (root.metrics.rowArt - width) / 2
            anchors.verticalCenter: parent.verticalCenter
            visible: row.game === null
            size: root.metrics.iconRow
            name: "trophy"
            color: row.tint
        }

        ProgressLines {
            id: lines

            x: row.contentX
            anchors.verticalCenter: parent.verticalCenter
            width: row.width - x - root.metrics.rowPadding
            metrics: root.metrics
            focused: row.focused
            //: The row of the achievements of all the games together.
            name: row.game === null ? qsTr("All games") : root.shell.titleName(row.game.game)
            detail: row.game === null ? root.finished(root.counts.finished) : Strings.platform(row.game.system, row.game.systemName)
            value: row.game === null ? Strings.number(root.counts.unlocked) : Strings.outOf(row.game.unlocked, row.game.total)
            share: root.share(row.game ?? root.counts)
        }
    }

    ScrollIndicator {
        x: list.x + list.width + (root.metrics.narrow ? root.metrics.scrollIndicatorGap : root.metrics.space3)
        y: list.y
        height: list.height
        visible: list.visible
        metrics: root.metrics
        total: list.contentHeight
        shown: list.height
        from: list.scroll
    }

    Column {
        x: root.width - root.metrics.marginX - width
        y: root.metrics.contentTop
        width: root.columnWidth - root.metrics.space3
        visible: !root.alone && list.visible
        spacing: root.metrics.space5

        Row {
            width: parent.width
            spacing: root.metrics.space5

            GamePicture {
                id: cover

                width: root.metrics.libraryTile
                visible: root.game !== null
                metrics: root.metrics
                shell: root.shell
                game: root.game?.game ?? -1
            }

            Avatar {
                width: root.metrics.libraryTile
                visible: root.game === null
                metrics: root.metrics
                picture: root.shell.avatarSource(root.shell.achievementsAvatar)
            }

            TitleWords {
                anchors.verticalCenter: parent.verticalCenter
                width: parent.width - cover.width - parent.spacing
                metrics: root.metrics
                nameStyle: root.game === null ? UiText.Display : UiText.Title
                nameLines: 2
                name: root.game === null ? Strings.number(root.counts.unlocked) : root.shell.titleName(root.game.game)
                //: Under how many achievements a player unlocked.
                facts: root.game === null ? [qsTr("achievements unlocked", "", root.counts.unlocked), root.finished(root.counts.finished)] : [Strings.platform(root.game.system, root.game.systemName)]
            }
        }

        Column {
            width: parent.width
            spacing: root.metrics.space3

            Item {
                width: parent.width
                height: root.metrics.headingLine

                UiText {
                    metrics: root.metrics
                    textStyle: UiText.Heading
                    text: Strings.percent(Math.floor(100 * bar.share))
                }

                UiText {
                    anchors.right: parent.right
                    anchors.bottom: parent.bottom
                    metrics: root.metrics
                    textStyle: UiText.Label
                    color: Tokens.textSecondary
                    //: How many achievements there are, the locked ones included.
                    text: root.game === null ? qsTr("%Ln in all", "", root.counts.total) : Strings.outOf(root.game.unlocked, root.game.total)
                }
            }

            ProgressBar {
                id: bar

                width: parent.width
                metrics: root.metrics
                share: root.share(root.game ?? root.counts)
            }
        }

        LatestUnlocks {
            width: parent.width
            maxHeight: root.metrics.contentBottom - parent.y - y
            shell: root.shell
            metrics: root.metrics
            unlocks: root.shell.latestUnlocks
            namesGames: root.game === null
        }
    }

    StageTemplate {
        anchors.fill: parent
        visible: root.empty
        shell: root.shell
        metrics: root.metrics
        active: root.active && root.empty
        icon: "trophy"
        title: qsTr("No achievements")
        body: root.canSignIn ? qsTr("The achievements of all your games show here.") : qsTr("None of your games has achievements yet.")
        //: The button that leads to the account that brings achievements.
        action: root.canSignIn ? qsTr("Add an account") : ""
        actionFocused: root.showsFocus
    }

    Connections {
        target: root.shell
        enabled: root.active && !root.empty

        function onBoundaryReached(direction) {
            push.play(direction);
        }
    }
}

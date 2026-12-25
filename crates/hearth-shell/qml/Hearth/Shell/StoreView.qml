pragma ComponentBehavior: Bound

import QtQuick
import Hearth.Design
import Hearth.Shell

// The page of a store, over the page "Add": the games of the account, as a grid, or why they
// do not show.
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

    readonly property var store: shell.store
    // Converted once for all the tiles: an account may have thousands of games.
    readonly property var games: shell.storeGames
    readonly property var marks: shell.storeMarks
    readonly property bool listed: store.content === Shell.StoreGames
    readonly property bool showsGames: listed && games.length > 0
    // What the button of the page does, when it has no games to show.
    readonly property string choice: {
        switch (store.content) {
        case Shell.StoreSignedOut:
        case Shell.StoreSessionEnded:
            return Strings.signIn;
        case Shell.StoreSilent:
        case Shell.StoreFailed:
            return qsTr("Try again");
        default:
            return "";
        }
    }
    readonly property bool waits: store.content === Shell.StoreWaiting || store.content === Shell.StoreSigningIn || store.content === Shell.StorePageOpening
    readonly property var hints: {
        const back = {
            button: HintBar.Back,
            label: qsTr("Back")
        };
        const options = {
            button: HintBar.Menu,
            label: qsTr("Options")
        };
        if (showsGames)
            return [back,
                {
                    button: HintBar.Accept,
                    label: action(marks[shell.storeFocus])
                }
            ];
        if (store.content === Shell.StorePageOpening)
            return [
                {
                    button: HintBar.Back,
                    label: Strings.cancel
                }
            ];
        if (store.content === Shell.StoreSigningIn)
            return [back];
        if (choice !== "")
            return [options, back,
                {
                    button: HintBar.Accept,
                    label: qsTr("Choose")
                }
            ];
        return [options, back];
    }

    // What A does on a game.
    function action(mark: var): string {
        if (!mark)
            return qsTr("Download");
        switch (mark.standing) {
        case Shell.StoreGameHere:
            return qsTr("Play");
        case Shell.StoreGameOpen:
            return qsTr("Resume");
        case Shell.StoreGameOlder:
            //: What a button does, on a game that a store has a newer version of.
            return qsTr("Update");
        default:
            //: What a button does, on a game being downloaded: shows how far the download of the focused game is.
            return qsTr("Show");
        }
    }

    function markIcon(standing: int): string {
        switch (standing) {
        case Shell.StoreGameHere:
            return "check";
        case Shell.StoreGamePaused:
            return "pause";
        case Shell.StoreGameStopped:
            return "warning";
        default:
            return "download-simple";
        }
    }

    function title(): string {
        switch (store.content) {
        case Shell.StoreGames:
            return qsTr("No games yet");
        case Shell.StoreSignedOut:
            return qsTr("You're not signed in");
        case Shell.StoreSessionEnded:
            return qsTr("Sign in again");
        case Shell.StoreNotConnected:
            return qsTr("Not connected");
        case Shell.StoreFailed:
            return qsTr("Your games couldn't be listed");
        default:
            return Strings.noAnswer(store.name);
        }
    }

    function body(): string {
        switch (store.content) {
        case Shell.StoreGames:
            //: %1 is the name of a store, such as "GOG".
            return qsTr("The games that you own on %1 show here.").arg(store.name);
        case Shell.StoreSignedOut:
            //: %1 is the name of a store, such as "GOG".
            return qsTr("Sign in to %1 to download the games that you own there.").arg(store.name);
        case Shell.StoreSessionEnded:
            //: %1 is the name of a store, such as "GOG".
            return qsTr("%1 asks who you are again, as it does from time to time.").arg(store.name);
        case Shell.StoreNotConnected:
            return qsTr("Connect the console to a network to see your games.");
        default:
            return qsTr("Try again in a moment.");
        }
    }

    Tabs {
        visible: root.showsGames && root.store.tabs > 1
        x: root.metrics.marginX
        y: root.metrics.tabBarTop
        width: parent.width - 2 * x
        shell: root.shell
        metrics: root.metrics
        labels: [qsTr("All", "games"), qsTr("On this console"),
            //: The games that a store has a newer version of.
            qsTr("Updates")].slice(0, root.store.tabs)
        current: root.store.tab
    }

    TileGrid {
        id: grid

        anchors.fill: parent
        visible: root.showsGames
        shell: root.shell
        metrics: root.metrics
        hintsLeft: root.hintsLeft
        focusIndex: Math.max(0, root.shell.storeFocus)
        name: root.games[root.shell.storeFocus]?.name ?? ""
        tabbed: root.store.tabs > 1
        active: root.active && root.showsGames
        model: root.games.length

        delegate: Item {
            id: cell

            required property int index
            readonly property var game: root.games[index]
            readonly property var mark: root.marks[index]

            z: tile.focused ? 1 : 0
            width: grid.cellWidth
            height: grid.cellHeight

            GameTile {
                id: tile

                width: grid.tile
                height: grid.tile
                metrics: root.metrics
                name: cell.game?.name ?? ""
                cover: cell.game?.cover ?? ""
                titleStyle: UiText.Label
                paused: cell.mark?.standing === Shell.StoreGameOpen
                focused: root.showsFocus && cell.index === root.shell.storeFocus

                TileMark {
                    visible: cell.mark !== undefined && cell.mark.standing !== Shell.StoreGameOlder && !tile.paused
                    metrics: root.metrics
                    icon: root.markIcon(cell.mark?.standing ?? Shell.StoreGameHere)
                    tint: cell.mark?.standing === Shell.StoreGameStopped ? Tokens.warning : Tokens.textPrimary
                }

                ProgressBar {
                    visible: (cell.mark?.share ?? 0) > 0
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.bottom: parent.bottom
                    anchors.margins: root.metrics.space3
                    height: root.metrics.sliderTrack
                    metrics: root.metrics
                    // Seen on any cover.
                    color: Tokens.bgElevated
                    reducedMotion: Motion.reduced
                    share: cell.mark?.share ?? 0
                }

                transform: Lift {
                    target: tile
                    focused: tile.focused
                    focusScale: Tokens.tileFocusScale
                }
            }
        }
    }

    StageTemplate {
        anchors.fill: parent
        visible: !root.showsGames && !root.waits
        shell: root.shell
        metrics: root.metrics
        active: root.active && visible
        icon: {
            switch (root.store.content) {
            case Shell.StoreGames:
                return "game-controller";
            case Shell.StoreSignedOut:
            case Shell.StoreSessionEnded:
                return "user";
            case Shell.StoreFailed:
                return "warning-circle";
            default:
                return "network";
            }
        }
        title: root.title()
        body: root.body()
        action: root.choice
        actionFocused: root.showsFocus
    }

    Spinner {
        id: spinner

        anchors.centerIn: parent
        visible: root.waits && root.visible && late.finished
        metrics: root.metrics
        color: Tokens.textPrimary
    }

    // A list that comes at once shows no spinner.
    Timer {
        id: late

        property bool finished: false

        interval: 500
        running: root.visible && root.waits
        onRunningChanged: if (running)
            finished = false
        onTriggered: finished = true
    }
}

pragma ComponentBehavior: Bound

import QtQuick
import Hearth.Design
import Hearth.Shell

// Home's library: the games or the apps, as a grid under the status bar and
// the tabs, with the title of the focused one on the line of the hints.
Item {
    id: root

    required property ShellController shell
    required property Metrics metrics
    // Whether the focused tile is drawn focused.
    required property bool showsFocus
    // The left edge of the hints, whose line the title is on.
    required property real hintsLeft
    // Whether the grid has the focus, and its edges answer.
    property bool active: false
    required property FirstFinger finger

    readonly property var platforms: shell.systems().filter(system => Strings.platform(system) !== "").sort((one, other) => Strings.platform(one).localeCompare(Strings.platform(other)))
    readonly property bool tabbed: shell.libraryTabs.length > 1
    // What stays behind fades while a game takes the screen.
    readonly property real restOpacity: shell.launchedGame >= 0 ? Tokens.launchDimLevel : 1

    function tabLabel(tab) {
        switch (tab) {
        case Shell.FavouritesTab:
            return qsTr("Favourites");
        case Shell.RecentlyAddedTab:
            return qsTr("Recently added");
        case Shell.TwoScreensTab:
            //: The games made for a console with two screens.
            return qsTr("Two screens");
        case Shell.AppsTab:
            return qsTr("Apps");
        default:
            //: Every game, beside the tab of the apps.
            return shell.libraryApps > 0 ? qsTr("Games") : qsTr("All", "games");
        }
    }

    function reportGrid() {
        shell.setLibraryGrid(grid.columns, grid.fullRows);
    }

    onPlatformsChanged: shell.setPlatformOrder(platforms)
    Component.onCompleted: {
        reportGrid();
        shell.setPlatformOrder(platforms);
    }

    Connections {
        target: root.shell

        function onLibraryTabChanged() {
            grid.followFocus();
        }
    }

    Tabs {
        id: tabs

        visible: root.tabbed
        x: root.metrics.marginX
        y: root.metrics.tabBarTop
        width: parent.width - 2 * x - (sorting.visible ? sorting.width + root.metrics.space5 : 0)
        opacity: root.restOpacity
        shell: root.shell
        metrics: root.metrics
        labels: root.shell.libraryTabs.map(root.tabLabel)
        current: Math.max(0, root.shell.libraryTabs.indexOf(root.shell.libraryTab))
        takesTouch: root.active
        onTapped: (finger, index) => root.shell.touchTapped(finger, Shell.LibraryTabs, index)

        Behavior on opacity {
            NumberAnimation {
                duration: Tokens.durationSlow
                easing.type: Tokens.easingMove
            }
        }
    }

    Row {
        id: sorting

        visible: root.shell.sortingOffered && root.shell.buttonLabels !== Controller.Remote
        anchors.right: parent.right
        anchors.rightMargin: root.metrics.marginX
        y: tabs.y + (tabs.height - height) / 2
        spacing: root.metrics.hintGlyphGap
        opacity: root.restOpacity

        Behavior on opacity {
            NumberAnimation {
                duration: Tokens.durationSlow
                easing.type: Tokens.easingMove
            }
        }

        ControllerGlyph {
            anchors.verticalCenter: parent.verticalCenter
            place: Controller.TopButton
            buttonLabels: root.shell.buttonLabels
            size: root.metrics.glyphSize
            color: Tokens.textPrimary
        }

        UiText {
            anchors.verticalCenter: parent.verticalCenter
            metrics: root.metrics
            textStyle: UiText.Label
            text: Strings.sortAndFilter
        }
    }

    UiText {
        visible: grid.count === 0
        x: root.metrics.marginX
        y: grid.contentTop
        width: parent.width - 2 * x
        metrics: root.metrics
        wrapMode: Text.Wrap
        text: qsTr("No games match these filters.")
    }

    TileGrid {
        id: grid

        anchors.fill: parent
        shell: root.shell
        metrics: root.metrics
        hintsLeft: root.hintsLeft
        focusIndex: root.shell.libraryFocus
        name: root.shell.libraryOpen ? root.shell.titleName(root.shell.libraryGame) : ""
        tabbed: root.tabbed
        active: root.active
        takesTouch: root.active && isMovedBy(root.finger)
        restOpacity: root.restOpacity
        onColumnsChanged: root.reportGrid()
        onFullRowsChanged: root.reportGrid()
        onScrollStarted: root.shell.touchScrolled(Shell.LibraryGrid, false)
        onScrollEnded: showsFocused => {
            if (root.shell.touchActs)
                root.shell.touchScrolled(Shell.LibraryGrid, showsFocused);
        }
        model: LibraryTab {
            sourceModel: root.shell
            order: root.shell.libraryOrder
        }

        delegate: Item {
            id: cell

            required property int index
            required property int game
            required property string name
            required property url cover
            readonly property bool launched: game === root.shell.launchedGame

            z: tile.focused || launched ? 1 : 0
            opacity: launched ? 1 : root.restOpacity
            width: grid.cellWidth
            height: grid.cellHeight

            Behavior on opacity {
                NumberAnimation {
                    duration: Tokens.durationSlow
                    easing.type: Tokens.easingMove
                }
            }

            GameTile {
                id: tile

                width: grid.tile
                height: grid.tile
                metrics: root.metrics
                name: cell.name
                cover: cell.cover
                titleStyle: UiText.Label
                paused: cell.game === root.shell.suspendedGame && !cell.launched
                away: root.shell.awayGames.includes(cell.game)
                spinner: cell.game === root.shell.spinnerGame
                focused: root.showsFocus && cell.index === root.shell.libraryFocus

                Tap {
                    id: tap

                    metrics: root.metrics
                    enabled: root.active
                    onTapped: point => root.shell.touchTapped(point.id, Shell.LibraryGrid, cell.index)
                }

                transform: Lift {
                    target: tile
                    focused: tile.focused
                    touched: tap.pressed
                    launched: cell.launched
                    focusScale: Tokens.tileFocusScale
                }
            }
        }
    }
}

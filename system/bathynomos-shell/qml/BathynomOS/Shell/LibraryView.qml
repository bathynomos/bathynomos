pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// Home's library: the games or the apps, as a grid under the status bar and
// the tabs, with the title of the focused one on the line of the hints. On a
// narrow screen the rows make pages, and the title has a line of its own.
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

    // The places in `shell.platforms` of those that have a name, by name.
    readonly property var platformOrder: {
        const names = shell.platforms.map(entry => Strings.platform(entry.system, entry.name));
        return [...names.keys()].filter(place => names[place] !== "").sort((one, other) => names[one].localeCompare(names[other]));
    }
    readonly property bool tabbed: shell.libraryTabs.length > 1
    // The game whose cover is away from its tile; -1 for none.
    required property int away

    // The tile that shows `game`, or null.
    function tileOf(game: int): Item {
        return grid.itemAt(shell.libraryOrder.indexOf(game))?.tile ?? null;
    }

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

    onPlatformOrderChanged: shell.setPlatformOrder(platformOrder)
    Component.onCompleted: {
        reportGrid();
        shell.setPlatformOrder(platformOrder);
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
        buttonLabels: root.shell.buttonLabels
        metrics: root.metrics
        labels: root.shell.libraryTabs.map(root.tabLabel)
        current: Math.max(0, root.shell.libraryTabs.indexOf(root.shell.libraryTab))
        takesTouch: root.active
        onTapped: (finger, index) => root.shell.touchTapped(finger, Shell.LibraryTabs, index)
    }

    SortingHint {
        id: sorting

        visible: root.shell.sortingOffered && root.shell.buttonLabels !== Controller.Remote
        anchors.right: parent.right
        anchors.rightMargin: root.metrics.marginX
        y: tabs.y + (tabs.height - height) / 2
        shell: root.shell
        metrics: root.metrics
    }

    UiText {
        visible: grid.count === 0
        x: root.metrics.marginX
        y: grid.firstTop
        width: parent.width - 2 * x
        metrics: root.metrics
        wrapMode: Text.Wrap
        text: Strings.noneMatches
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
        finger: root.finger
        onColumnsChanged: root.reportGrid()
        onFullRowsChanged: root.reportGrid()
        onScrollStarted: root.shell.touchScrolled(Shell.LibraryGrid, false)
        onScrollEnded: showsFocused => root.shell.touchScrolled(Shell.LibraryGrid, showsFocused)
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
            readonly property alias tile: tile

            z: tile.focused ? 1 : 0
            width: grid.cellWidth
            height: grid.cellHeight

            GameTile {
                id: tile

                visible: cell.game !== root.away
                width: grid.tile
                height: grid.tile
                metrics: root.metrics
                name: cell.name
                cover: cell.cover
                titleStyle: root.metrics.narrow ? UiText.Label : UiText.Heading
                paused: cell.game === root.shell.suspendedGame && cell.game !== root.shell.launchedGame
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
                    focusScale: Tokens.tileFocusScale
                }
            }
        }
    }
}

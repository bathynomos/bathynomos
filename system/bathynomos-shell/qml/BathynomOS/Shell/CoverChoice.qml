pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// The covers that a game can have: its own, the one chosen before, then the pictures of the USB
// drives. Without any picture, a stage says what is missing.
Item {
    id: root

    required property ShellController shell
    required property Metrics metrics
    // The left edge of the hints, whose line the name is on.
    required property real hintsLeft
    // Whether the page has the focus, and its edges answer.
    required property bool active
    readonly property var covers: shell.coversToChoose
    readonly property bool staged: shell.noPictures !== Shell.PicturesShow
    // Whether the player chose another cover than that of the game.
    readonly property bool changed: covers.length > 0 && !covers[0].inUse
    //: The button that gives a game the cover that it came with.
    readonly property string original: qsTr("Use the original")
    readonly property var hints: {
        const back = {
            button: HintBar.Back,
            label: qsTr("Back")
        };
        const use = {
            button: HintBar.Accept,
            //: Gives the game the focused picture as its cover.
            label: staged ? original : qsTr("Use")
        };
        return staged && !changed ? [back] : [back, use];
    }

    function nameOf(index: int): string {
        const cover = covers[index];
        if (!cover)
            return "";
        if (index === 0)
            //: The cover that a game came with.
            return qsTr("Original cover");
        return cover.inUse ? qsTr("Current cover") : cover.name;
    }

    // The tiles that are there stay as others come.
    function follow(): void {
        const kept = Math.min(tiles.count, covers.length);
        if (kept < tiles.count)
            tiles.remove(kept, tiles.count - kept);
        covers.forEach((cover, index) => {
            const tile = {
                picture: cover.cover.toString(),
                inUse: cover.inUse
            };
            if (index >= kept)
                tiles.append(tile);
            else if (tiles.get(index).picture !== tile.picture || tiles.get(index).inUse !== tile.inUse)
                tiles.set(index, tile);
        });
    }

    onCoversChanged: follow()
    Component.onCompleted: follow()

    ListModel {
        id: tiles
    }

    TileGrid {
        id: grid

        anchors.fill: parent
        visible: !root.staged
        shell: root.shell
        metrics: root.metrics
        hintsLeft: root.hintsLeft
        focusIndex: Math.max(0, root.shell.coverChoiceFocus)
        name: root.nameOf(root.shell.coverChoiceFocus)
        tabbed: false
        active: root.active && !root.staged
        model: tiles

        delegate: Item {
            id: cell

            required property int index
            required property string picture
            required property bool inUse

            z: tile.focused ? 1 : 0
            width: grid.cellWidth
            height: grid.cellHeight

            GameTile {
                id: tile

                width: grid.tile
                height: grid.tile
                metrics: root.metrics
                name: root.shell.titleName(root.shell.optionsGame)
                showsTitle: cell.index === 0
                cover: cell.picture
                titleStyle: root.metrics.narrow ? UiText.Label : UiText.Heading
                focused: root.active && cell.index === root.shell.coverChoiceFocus

                TileMark {
                    visible: cell.inUse
                    metrics: root.metrics
                    icon: "check"
                    atRight: true
                }

                transform: Lift {
                    target: tile
                    focused: tile.focused
                    touched: false
                    focusScale: Tokens.tileFocusScale
                }
            }
        }
    }

    StageTemplate {
        anchors.fill: parent
        visible: root.staged
        shell: root.shell
        metrics: root.metrics
        active: root.active && root.staged
        icon: "usb"
        title: root.shell.noPictures === Shell.NoneOnDrive ? qsTr("No pictures on this USB drive") : qsTr("Connect a USB drive")
        body: qsTr("Its PNG and JPEG pictures show here. The one you choose is copied to the console.")
        action: root.changed ? root.original : ""
        actionFocused: root.active
    }
}

pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design

// Titles side by side under their heading. The covers have one height, and each its own
// width.
Column {
    id: root

    required property Metrics metrics
    required property string heading
    // Each has a `name`, and may have a `cover`, the `shape` of it, its width over its
    // height, and the `share` of it that is behind the player.
    required property list<var> entries
    // The tile that has the focus; -1 for none.
    required property int focusIndex
    required property real tileHeight
    // Whether the names are under the covers, where nothing else tells them.
    property bool named: false

    // A finger touched a tile, or stayed on it.
    signal chosen(index: int)
    signal held(index: int)
    // It moves the tiles.
    signal moved

    readonly property real wordsRoom: metrics.wordsRoom(tileHeight)

    spacing: wordsRoom

    UiText {
        x: root.metrics.marginX
        width: root.width - 2 * x
        metrics: root.metrics
        textStyle: UiText.Label
        text: root.heading
        elide: Text.ElideRight
    }

    ListView {
        id: tiles

        // The margin that the tiles were placed with.
        property real placed: 0

        // The first tile stays under the heading when the window turns.
        onLeftMarginChanged: {
            if (contentX < 1 - placed)
                contentX = -leftMargin;
            placed = leftMargin;
        }

        width: root.width
        height: root.tileHeight + (root.named ? root.wordsRoom + root.metrics.captionLine : 0)
        orientation: ListView.Horizontal
        spacing: root.metrics.homeTileGap
        leftMargin: root.metrics.marginX
        rightMargin: root.metrics.marginX
        boundsBehavior: Flickable.StopAtBounds
        onMovementStarted: root.moved()
        onMovementEnded: root.moved()
        model: root.entries
        // A tile is there before it is seen.
        cacheBuffer: width
        currentIndex: root.focusIndex
        highlightRangeMode: ListView.ApplyRange
        preferredHighlightBegin: root.metrics.marginX
        preferredHighlightEnd: width - root.metrics.marginX
        highlightMoveDuration: Motion.reduced ? 0 : Tokens.durationSlow
        highlightMoveVelocity: -1

        delegate: Column {
            id: entry

            required property var modelData
            required property int index

            z: tile.z
            spacing: root.wordsRoom

            MediaTile {
                id: tile

                width: Math.round(height * (entry.modelData.shape ?? 1))
                height: root.tileHeight
                metrics: root.metrics
                name: entry.modelData.name
                cover: entry.modelData.cover ?? ""
                share: entry.modelData.share ?? -1
                focused: entry.index === root.focusIndex
                onChosen: root.chosen(entry.index)
                onHeld: root.held(entry.index)
            }

            UiText {
                width: tile.width
                visible: root.named
                metrics: root.metrics
                textStyle: UiText.Caption
                color: Tokens.textSecondary
                text: entry.modelData.name
                elide: Text.ElideRight
            }
        }
    }
}

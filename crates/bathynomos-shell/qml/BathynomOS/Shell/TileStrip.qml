import QtQuick
import BathynomOS.Design

// A row of tiles that goes on past the edges of the screen
// (`docs/design/templates.md`, T10). It moves by whole tiles, as little as keeps the focused one
// between the margins; the tiles out of view are not made.
Item {
    id: root

    required property Metrics metrics
    required property real tile
    property alias model: row.model
    property alias delegate: row.delegate
    required property int focusIndex
    readonly property real step: tile + metrics.homeTileGap
    // Tiles that fit whole between the margins.
    readonly property int fit: Math.max(1, Math.floor((width - 2 * metrics.marginX + metrics.homeTileGap) / step))
    property int first: 0

    function followFocus() {
        let target = first;
        if (focusIndex < target)
            target = focusIndex;
        else if (focusIndex >= target + fit)
            target = focusIndex - fit + 1;
        first = Math.max(0, Math.min(target, row.count - fit));
    }

    implicitHeight: tile
    onFocusIndexChanged: followFocus()
    // As if the row had just been opened.
    onFitChanged: {
        first = 0;
        followFocus();
    }

    ListView {
        id: row

        property real scroll: root.first * root.step

        anchors.fill: parent
        orientation: ListView.Horizontal
        interactive: false
        spacing: root.metrics.homeTileGap
        leftMargin: root.metrics.marginX
        rightMargin: root.metrics.marginX
        contentX: scroll - leftMargin
        highlightFollowsCurrentItem: false
        onCountChanged: root.followFocus()

        Behavior on scroll {
            enabled: !Motion.reduced

            SpringAnimation {
                spring: Tokens.scrollSpring
                damping: Tokens.scrollDamping
            }
        }
    }
}

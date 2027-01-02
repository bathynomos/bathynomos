import QtQuick
import BathynomOS.Design

// The rows of a list, one under the other at their own heights, each at the
// `top` of its place. When they do not fit they scroll by whole rows, the
// focused one with one row of context on each side when there is room. The scroll
// stops for each row at the `stop` of its place: its top, or that of the header above
// it. The last stop may leave room under the last row, which a Flickable would take
// back when its size changes.
Item {
    id: root

    default property alias content: column.data
    required property Metrics metrics
    required property int focusIndex
    // The first row that takes the focus: those before it show with it.
    property int firstFocus: 0
    // The rows, in order; one may have a `gapAbove`, a `headerHeight` and a `footerHeight`.
    readonly property var items: Array.from(column.children).filter(item => !(item instanceof Repeater))
    // A `{ top, bottom, stop }` for each row.
    property var places: {
        let end = 0;
        return items.map(item => {
            const stop = end + (item.gapAbove ?? 0);
            const top = stop + (item.headerHeight ?? 0);
            end = top + item.height + (item.footerHeight ?? 0);
            return {
                top: top,
                bottom: end,
                stop: stop
            };
        });
    }
    // Under the last row.
    property real endRoom: 0
    // The stop that the scroll goes to.
    property real target: 0
    property real scroll: target
    readonly property real contentHeight: listEnd()
    // Whether the list is where its focus took it. Until then, the rows and the height
    // that come as it is made do not count as a move.
    property bool placed: false

    // A signal, and not a function called later: a page can close before, and its functions
    // with it.
    signal rowsChanged

    // Where a row of `items` goes.
    function topOf(item) {
        return places[items.indexOf(item)]?.top ?? 0;
    }

    function listEnd() {
        return places.length > 0 ? places[places.length - 1].bottom + endRoom : 0;
    }

    function followFocus() {
        const last = places.length - 1;
        const from = placed ? target : 0;
        // The first stop from which the list shows down to `end`.
        const stopFor = end => (places.find(place => place.stop >= end - height) ?? places[last]).stop;
        const furthest = last < 0 ? 0 : stopFor(listEnd());
        if (focusIndex < 0 || focusIndex > last) {
            target = Math.min(from, furthest);
            return;
        }
        const below = focusIndex < last ? places[focusIndex + 1].bottom : listEnd();
        const above = places[focusIndex > firstFocus ? focusIndex - 1 : 0].stop;
        const withContext = Math.min(Math.max(from, stopFor(below)), furthest, above);
        // A row higher than the list shows from its start.
        const whole = Math.min(stopFor(places[focusIndex].bottom), places[focusIndex].stop);
        target = Math.max(withContext, whole);
    }

    onFocusIndexChanged: followFocus()
    // Once all the rows are there.
    onPlacesChanged: Qt.callLater(rowsChanged)
    onRowsChanged: {
        followFocus();
        placed = places.length > 0;
    }
    onHeightChanged: followFocus()

    clip: true

    Behavior on scroll {
        enabled: root.placed && !Motion.reduced

        SpringAnimation {
            spring: Tokens.scrollSpring
            damping: Tokens.scrollDamping
        }
    }

    Item {
        id: column

        y: -root.scroll
        width: root.width
        height: root.contentHeight
    }
}

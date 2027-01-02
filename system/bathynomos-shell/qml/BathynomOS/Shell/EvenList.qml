import QtQuick
import BathynomOS.Design

// A list whose rows are all of one height. It is as high as they are and at most
// `maxHeight`, past which it scrolls. It makes only the rows that show, none while it
// is hidden: there may be thousands.
RowList {
    id: root

    required property int count
    required property real rowHeight
    required property real maxHeight
    // How many rows are made, for a Repeater.
    readonly property int made: visible ? Math.max(0, Math.min(count, Math.ceil(maxHeight / rowHeight) + 1)) : 0
    readonly property int firstMade: Math.max(0, Math.min(count - made, Math.floor(scroll / rowHeight)))

    // Where the made row of this index is among all of them: it keeps its place while
    // that shows.
    function placeOf(index: int): int {
        return firstMade + ((index - firstMade) % made + made) % made;
    }

    height: Math.min(contentHeight, maxHeight)
    places: Array.from({
        length: count
    }, (_, i) => ({
                top: i * rowHeight,
                bottom: (i + 1) * rowHeight,
                stop: i * rowHeight
            }))
}

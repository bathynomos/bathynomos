import QtQuick
import BathynomOS.Design

// A list of choices on a page of its own: its name, then its rows, which
// scroll past the height of the page.
Item {
    id: root

    required property Metrics metrics
    property alias title: title.text
    property alias rows: list.rows
    property alias focusIndex: list.focusIndex
    property alias showsFocus: list.showsFocus
    // Where the rows end.
    readonly property real rowsBottom: list.y + list.height

    // Shows, over the rows, the letter that a jump reached.
    function showLetter(letter) {
        jump.show(letter);
    }

    UiText {
        id: title

        x: root.metrics.rowPadding
        // Qt does not elide a text that passes a fractional width by less than a pixel.
        width: Math.floor(parent.width - 2 * x)
        metrics: root.metrics
        textStyle: UiText.Heading
        elide: Text.ElideRight
    }

    ChoiceList {
        id: list

        y: root.metrics.headingLine + root.metrics.space4
        width: parent.width
        maxHeight: parent.height - y
        metrics: root.metrics
    }

    ScrollFade {
        anchors.bottom: list.bottom
        width: parent.width
        metrics: root.metrics
        hidden: list.contentHeight - list.scroll - list.height
    }

    JumpLetter {
        id: jump

        y: list.y
        width: list.width
        height: list.height
        metrics: root.metrics
    }
}

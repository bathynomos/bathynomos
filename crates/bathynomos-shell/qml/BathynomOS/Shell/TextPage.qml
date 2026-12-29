pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design

// A page of text, such as a licence: its name, then its paragraphs, which
// scroll. It makes only the paragraphs around those that show: there may be
// thousands.
Item {
    id: root

    required property Metrics metrics
    property alias title: title.text
    // Under the title; empty for none.
    property alias summary: summary.text
    // An empty one leaves a gap, between two texts.
    required property var paragraphs
    // Whether the text shows from its start, without a move.
    property bool opens: false
    // Where the text goes, in the coordinates of the list.
    property real target: 0

    // The ends of the text that show.
    signal scrolled(start: bool, end: bool)

    function scroll(page: bool, forward: bool) {
        // A line of the page before stays in sight.
        const step = page ? list.height - metrics.bodyLine : metrics.bodyLine;
        target = within(target + (forward ? step : -step));
        tell();
    }

    // The list knows where the text starts and ends once it has made its first or
    // its last paragraph.
    function start(): real {
        return list.itemAtIndex(0)?.y ?? (list.count > 0 ? -Infinity : 0);
    }

    function end(): real {
        const last = list.itemAtIndex(list.count - 1);
        if (last)
            return Math.max(start(), last.y + last.height - list.height);
        return list.count > 0 ? Infinity : 0;
    }

    function within(y: real): real {
        return Math.max(start(), Math.min(end(), y));
    }

    function tell() {
        scrolled(target <= start(), target >= end());
    }

    // A paragraph made on the way may show that the text ends before the target.
    function settle() {
        if (!visible)
            return;
        target = within(target);
        tell();
    }

    function restart() {
        opens = true;
        list.positionViewAtBeginning();
        list.forceLayout();
        target = list.contentY;
        opens = false;
        Qt.callLater(settle);
    }

    onParagraphsChanged: restart()
    onVisibleChanged: {
        if (visible)
            restart();
    }

    UiText {
        id: title

        x: root.metrics.rowPadding
        width: parent.width - 2 * x
        metrics: root.metrics
        textStyle: UiText.Heading
        elide: Text.ElideRight
    }

    UiText {
        id: summary

        x: root.metrics.rowPadding
        anchors.top: title.bottom
        visible: text !== ""
        width: parent.width - 2 * x
        metrics: root.metrics
        textStyle: UiText.Label
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
    }

    ListView {
        id: list

        property real position: root.target

        anchors.top: summary.visible ? summary.bottom : title.bottom
        anchors.topMargin: root.metrics.space4
        anchors.bottom: parent.bottom
        x: root.metrics.rowPadding
        // Beside a wide text, room is left for the scroll indicator; it is in the margin of a narrow one.
        width: Math.min(root.metrics.readingWidth, parent.width - 2 * x - (root.metrics.narrow ? 0 : root.metrics.scrollIndicatorGap + root.metrics.scrollIndicatorWidth))
        clip: true
        interactive: false
        cacheBuffer: Math.max(0, height)
        contentY: position
        model: root.paragraphs
        onContentYChanged: Qt.callLater(root.settle)
        onHeightChanged: Qt.callLater(root.settle)

        spacing: root.metrics.space3

        delegate: UiText {
            required property string modelData

            width: list.width
            metrics: root.metrics
            wrapMode: Text.Wrap
            text: modelData
        }

        Behavior on position {
            enabled: !Motion.reduced && !root.opens

            SpringAnimation {
                spring: Tokens.scrollSpring
                damping: Tokens.scrollDamping
            }
        }
    }

    ScrollFade {
        anchors.top: list.top
        width: parent.width
        metrics: root.metrics
        atTop: true
        hidden: list.contentY - list.originY
    }

    ScrollFade {
        anchors.bottom: list.bottom
        width: parent.width
        metrics: root.metrics
        hidden: list.originY + list.contentHeight - list.contentY - list.height
    }

    ScrollIndicator {
        anchors.left: list.right
        anchors.leftMargin: root.metrics.scrollIndicatorGap
        y: list.y
        height: list.height
        metrics: root.metrics
        total: list.contentHeight
        shown: list.height
        from: Math.max(0, list.contentY - list.originY)
    }
}

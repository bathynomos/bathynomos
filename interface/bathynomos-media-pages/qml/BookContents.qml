pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Media

// The chapters of a novel, and the page of each.
Item {
    id: root

    required property MediaSpace space
    required property Metrics metrics
    required property bool shown

    readonly property var view: space.book

    opacity: shown ? 1 : 0
    visible: opacity > 0
    enabled: shown
    onShownChanged: {
        if (shown)
            list.positionViewAtIndex(view.focus, ListView.Center);
    }

    Behavior on opacity {
        NumberAnimation {
            duration: Motion.reduced ? 0 : root.shown ? Tokens.durationBase : Tokens.durationLeave
        }
    }

    Rectangle {
        anchors.fill: parent
        color: Tokens.bgBase
    }

    UiText {
        x: root.metrics.marginX
        y: root.metrics.marginTop
        width: parent.width - 2 * x
        metrics: root.metrics
        textStyle: UiText.Heading
        elide: Text.ElideRight
        text: Words.name(root.view.book)
    }

    ListView {
        id: list

        anchors.horizontalCenter: parent.horizontalCenter
        y: root.metrics.contentTop
        width: Math.min(parent.width - 2 * (root.metrics.marginX - root.metrics.rowPadding), root.metrics.readingWidth)
        height: root.metrics.contentBottom - y
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        model: root.view.entries ?? 0
        currentIndex: root.view.contents ? root.view.focus : -1
        highlightMoveDuration: Motion.reduced ? 0 : Tokens.durationBase
        highlightRangeMode: ListView.ApplyRange
        preferredHighlightBegin: height / 3
        preferredHighlightEnd: 2 * height / 3

        delegate: EntryRow {
            id: row

            required property int index

            readonly property var about: (root.view.edition, root.view.pages, root.space.entryAt(index))

            width: ListView.view.width
            metrics: root.metrics
            deep: about.deep ?? 0
            name: about.name ?? ""
            value: about.page === undefined ? "" : Words.number(about.page + 1)
            focused: ListView.isCurrentItem
            onChosen: root.space.choose(index)
        }
    }
}

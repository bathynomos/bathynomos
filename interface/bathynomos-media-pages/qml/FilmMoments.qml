pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Media

// The pictures of the film around the place that is looked for, side by side, and its time
// above them.
Column {
    id: root

    required property MediaSpace space
    required property Metrics metrics

    readonly property var view: space.film
    readonly property int place: view.moment ?? 0
    readonly property real cardWidth: metrics.playerStripFocus * (view.momentShape ?? 1)

    spacing: metrics.space4

    UiText {
        anchors.horizontalCenter: parent.horizontalCenter
        metrics: root.metrics
        textStyle: UiText.Heading
        text: Words.moment(root.view)
    }

    ListView {
        id: pictures

        // The place where the search starts is there at once.
        function settle(): void {
            currentIndex = root.place;
            positionViewAtIndex(root.place, ListView.Center);
        }

        width: parent.width
        height: root.metrics.playerStripFocus
        visible: root.view.moments > 0
        orientation: ListView.Horizontal
        interactive: false
        spacing: root.metrics.space3
        model: root.visible ? root.view.moments : 0
        onModelChanged: settle()
        onWidthChanged: settle()
        highlightRangeMode: ListView.StrictlyEnforceRange
        preferredHighlightBegin: (width - root.cardWidth) / 2
        preferredHighlightEnd: preferredHighlightBegin + root.cardWidth
        highlightMoveDuration: Motion.reduced ? 0 : Tokens.durationFast
        highlightMoveVelocity: -1

        Connections {
            target: root

            function onPlaceChanged() {
                pictures.currentIndex = root.place;
            }
        }

        delegate: Item {
            id: entry

            required property int index

            readonly property bool current: index === root.place

            width: root.cardWidth
            height: root.metrics.playerStripFocus

            Moment {
                anchors.centerIn: parent
                height: entry.current ? parent.height : root.metrics.playerStrip
                width: height * root.view.momentShape
                opacity: entry.current ? 1 : 0.65
                space: root.space
                metrics: root.metrics
                index: entry.index
            }

            FocusRing {
                visible: entry.current
                metrics: root.metrics
                targetRadius: root.metrics.radiusSmall
            }
        }
    }
}

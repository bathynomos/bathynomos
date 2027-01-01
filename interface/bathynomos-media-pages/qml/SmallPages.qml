pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Media

// The pages of a book, small and side by side, to find one from afar. The one where the
// reader is stands higher than the others.
ListView {
    id: root

    required property MediaSpace space
    required property Metrics metrics
    required property bool focused
    // The place that a finger looks for on the bar, or -1.
    required property int sought

    readonly property var view: space.book
    readonly property bool paired: view.display === MediaSpace.TwoPages
    readonly property int place: sought < 0 ? view.spread ?? 0 : sought
    readonly property real cardWidth: shaped(metrics.playerStrip)

    function shaped(height: real): real {
        return (paired ? 2 : 1) * height / 1.5;
    }

    // Goes there at once, from wherever it is.
    function settle(): void {
        positionViewAtIndex(place, ListView.Center);
    }

    height: metrics.playerStripFocus
    orientation: ListView.Horizontal
    layoutDirection: view.goesLeft ? Qt.RightToLeft : Qt.LeftToRight
    spacing: metrics.space3
    cacheBuffer: 0
    // None is read before it is seen.
    model: visible ? view.spreads ?? 0 : 0
    onModelChanged: {
        // Another model forgets it, and a turn would start from the first page.
        currentIndex = place;
        settle();
    }
    onWidthChanged: settle()
    onPlaceChanged: {
        currentIndex = place;
        if (sought >= 0)
            settle();
    }
    highlightRangeMode: ListView.ApplyRange
    // The one where the reader is stays in the middle, be it the first or the last.
    leftMargin: (width - cardWidth) / 2
    rightMargin: leftMargin
    preferredHighlightBegin: leftMargin
    preferredHighlightEnd: leftMargin + cardWidth
    highlightMoveDuration: Motion.reduced ? 0 : Tokens.durationSlow
    highlightMoveVelocity: -1

    delegate: Item {
        id: entry

        required property int index

        readonly property var pages: (root.view.edition, root.space.spreadAt(index).pages ?? [])
        readonly property bool current: index === root.place

        // Many only go by on the way to a far page, and are not read.
        property bool stays: false

        width: root.shaped(height)
        height: current ? root.metrics.playerStripFocus : root.metrics.playerStrip
        anchors.verticalCenter: parent?.verticalCenter

        Timer {
            interval: Tokens.durationBase
            running: true
            onTriggered: entry.stays = true
        }

        Row {
            id: row

            layoutDirection: root.layoutDirection
            opacity: entry.current ? 1 : 0.65
            anchors.horizontalCenter: parent.horizontalCenter

            Repeater {
                model: entry.pages

                delegate: Rectangle {
                    id: small

                    required property var modelData

                    // One that is as wide as two takes their place.
                    readonly property bool wide: root.paired && modelData.width > modelData.height
                    readonly property real shape: modelData.width / modelData.height
                    readonly property real readHeight: root.metrics.playerStripFocus

                    width: wide || !root.paired ? entry.width : entry.width / 2
                    height: entry.height
                    color: Tokens.bgElevated
                    clip: true

                    Image {
                        anchors.fill: parent
                        source: entry.stays ? small.modelData.small + Math.ceil(Math.max(readHeight / 1.5, readHeight * small.shape) * Screen.devicePixelRatio) : ""
                        // Of the two sides of the screen, for the same pictures to do when it turns.
                        readonly property real readHeight: small.readHeight
                        cache: false
                        fillMode: Image.PreserveAspectCrop
                        verticalAlignment: Image.AlignTop
                    }
                }
            }
        }

        Item {
            anchors.fill: row

            FocusRing {
                visible: entry.current && root.focused
                metrics: root.metrics
                targetRadius: 0
            }
        }

        TapHandler {
            acceptedDevices: PointerDevice.TouchScreen
            onTapped: root.space.seekTo(entry.index)
        }
    }
}

pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Media

// The pages of a book, and what the reader calls over them.
Item {
    id: root

    required property MediaSpace space
    required property Metrics metrics

    readonly property var view: space.book
    readonly property bool bare: !view.controls && !view.ended
    // What the main button and that of back do, over the pages.
    readonly property string accept: view.ended ? (view.next ? qsTr("Read on") : qsTr("Close the book")) : controls.accept
    readonly property string back: view.ended ? qsTr("Close the book") : qsTr("Hide")

    function resize(): void {
        if (width > 0 && height > 0)
            space.resize(width, height, Screen.devicePixelRatio);
    }

    onWidthChanged: Qt.callLater(resize)
    onHeightChanged: Qt.callLater(resize)
    Component.onCompleted: resize()
    transform: Nudge {
        id: push

        metrics: root.metrics
    }

    Connections {
        target: root.space

        function onNudged(direction) {
            push.play(direction);
        }
    }

    Loader {
        anchors.fill: parent
        sourceComponent: {
            if (root.view.display === undefined)
                return null;
            return root.view.display === MediaSpace.Strip ? strip : spreads;
        }
    }

    Component {
        id: spreads

        SpreadPages {
            space: root.space
            metrics: root.metrics
        }
    }

    Component {
        id: strip

        StripPages {
            space: root.space
            metrics: root.metrics
        }
    }

    BookControls {
        id: controls

        anchors.fill: parent
        space: root.space
        metrics: root.metrics
        shown: root.view.controls === true
    }

    BookEnd {
        anchors.fill: parent
        space: root.space
        metrics: root.metrics
        shown: root.view.ended === true
    }
}

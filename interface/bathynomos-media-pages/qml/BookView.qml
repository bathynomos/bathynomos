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
    readonly property bool bare: !view.controls && !view.contents && !view.settings && !view.ended
    // The paper of a novel and its ink.
    readonly property color paper: [Tokens.paperDark, Tokens.paperSepia, Tokens.paperLight][view.paper ?? 0]
    readonly property color ink: [Tokens.inkDark, Tokens.inkSepia, Tokens.inkLight][view.paper ?? 0]
    // What the main button and that of back do, over the pages.
    readonly property string accept: {
        if (view.ended)
            return view.next ? qsTr("Read on") : qsTr("Close the book");
        if (view.contents)
            return qsTr("Read from here");
        return view.settings ? qsTr("Change") : controls.accept;
    }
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

    Rectangle {
        anchors.fill: parent
        visible: root.view.isText === true
        color: root.paper
    }

    Loader {
        anchors.fill: parent
        enabled: !root.view.contents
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
            ink: root.view.isText ? `${root.ink}`.slice(-6) : ""
        }
    }

    Component {
        id: strip

        StripPages {
            space: root.space
            metrics: root.metrics
        }
    }

    Waiting {
        anchors.centerIn: parent
        metrics: root.metrics
        expected: root.view.waiting === true
    }

    UiText {
        x: ((look.shown && look.beside ? parent.width - look.room : parent.width) - width) / 2
        y: parent.height - height - root.metrics.space4
        visible: root.view.isNumbered === true && root.view.first !== undefined
        metrics: root.metrics
        textStyle: UiText.Caption
        color: root.ink
        text: visible ? Words.numbers(root.view.first + 1, root.view.last + 1) : ""
    }

    BookControls {
        id: controls

        anchors.fill: parent
        space: root.space
        metrics: root.metrics
        shown: root.view.controls === true
    }

    BookContents {
        anchors.fill: parent
        space: root.space
        metrics: root.metrics
        shown: root.view.contents === true
    }

    BookText {
        id: look

        anchors.fill: parent
        space: root.space
        metrics: root.metrics
        shown: root.view.settings === true
    }

    BookEnd {
        anchors.fill: parent
        space: root.space
        metrics: root.metrics
        shown: root.view.ended === true
    }
}

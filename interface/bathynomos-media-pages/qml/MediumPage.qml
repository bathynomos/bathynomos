import QtQuick
import BathynomOS.Design

// T10 Browse. What the player has of one medium: what suits it first, then all of it. The
// program has its title and the tabs of the media over it, and its hints under it.
Item {
    id: root

    required property Metrics metrics
    // Those of SectionList.
    property alias sections: list.sections
    property alias focusSection: list.focusSection
    property alias focusIndex: list.focusIndex
    readonly property alias columns: list.columns
    // What the program has at the top and at the bottom.
    property real headHeight: metrics.tabbedContentTop
    property real footHeight: metrics.viewHeight - metrics.contentBottom

    // A finger touched an entry, or stayed on it.
    signal chosen(section: int, index: int)
    signal held(section: int, index: int)

    SectionList {
        id: list

        anchors.fill: parent
        metrics: root.metrics
        headHeight: root.headHeight
        footHeight: root.footHeight
        onChosen: (section, index) => root.chosen(section, index)
        onHeld: (section, index) => root.held(section, index)
    }

    // What scrolls goes under the tabs and the hints.
    Rectangle {
        width: parent.width
        height: root.headHeight - root.metrics.space4
        color: Tokens.bgBase
    }

    Rectangle {
        anchors.bottom: parent.bottom
        width: parent.width
        height: root.footHeight
        color: Tokens.bgBase
    }

    Fade {
        y: root.headHeight - root.metrics.space4
        width: parent.width
        height: root.metrics.space4
        rotation: 180
    }

    Fade {
        anchors.bottom: parent.bottom
        anchors.bottomMargin: root.footHeight
        width: parent.width
        height: root.metrics.hintFade
        visible: !list.atYEnd
    }
}

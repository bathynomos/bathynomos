import QtQuick
import BathynomOS.Design

// T11 Item. A title, what to do with it, and what it holds. The program has its hints
// under it.
Item {
    id: root

    required property Metrics metrics
    required property string name
    required property string facts
    property string summary
    // Empty for none.
    property url logo
    // The picture of a film or of a series; any other title has its cover there.
    property url backdrop
    property url cover
    // From 0 to 1; negative for a title that is not under way.
    property real share: -1
    // Those of ActionRow.
    required property string action
    required property string icon
    required property list<var> others
    // Those of SectionList.
    property alias sections: list.sections
    // -1 for the actions, whose places are those of ActionRow. `focusIndex` is -1 under a
    // finger.
    required property int focusSection
    required property int focusIndex
    // What the program has at the bottom.
    property real footHeight: metrics.viewHeight - metrics.contentBottom

    readonly property bool upright: height > width
    // How far the page went from its start.
    readonly property real scrolled: list.contentY - list.originY

    // A finger touched an action, by its place, or an entry, or stayed on an entry.
    signal acted(index: int)
    signal chosen(section: int, index: int)
    signal held(section: int, index: int)

    Artwork {
        y: root.upright ? -Math.max(0, root.scrolled) : 0
        width: parent.width
        height: parent.height
        picture: root.backdrop.toString() !== "" ? root.backdrop : root.cover
        covers: root.backdrop.toString() === ""
        across: root.upright
    }

    // Lists are read over the ground.
    Rectangle {
        anchors.fill: parent
        visible: !root.upright
        color: Tokens.bgBase
        opacity: Math.max(0, Math.min(0.85, 2 * root.scrolled / height))
    }

    SectionList {
        id: list

        anchors.fill: parent
        metrics: root.metrics
        focusSection: root.focusSection
        focusIndex: root.focusIndex
        footHeight: root.footHeight
        entryWidth: Math.min(width - 2 * root.metrics.marginX, root.metrics.readingWidth)
        onChosen: (section, index) => root.chosen(section, index)
        onHeld: (section, index) => root.held(section, index)

        // The first row under it shows whole.
        header: Item {
            readonly property real row: list.headingHeight + root.metrics.mediaTileMiddle + root.metrics.wordsRoom(root.metrics.mediaTileMiddle) + root.metrics.captionLine + root.metrics.hintFade

            width: list.width
            height: Math.max(words.height + root.metrics.space5 + root.metrics.space6, root.upright ? 0.5 * root.height + 0.5 * words.height : root.height - root.footHeight - row)

            Column {
                id: words

                x: root.metrics.marginX
                anchors.bottom: parent.bottom
                anchors.bottomMargin: root.metrics.space5
                width: Math.min(parent.width - 2 * x, root.metrics.readingWidth)
                spacing: root.metrics.space4

                TitleWords {
                    width: parent.width
                    metrics: root.metrics
                    name: root.name
                    facts: root.facts
                    logo: root.logo
                    large: true
                }

                UiText {
                    width: root.upright ? parent.width : Math.min(parent.width, 0.5 * root.width)
                    visible: text !== ""
                    metrics: root.metrics
                    text: root.summary
                    wrapMode: Text.Wrap
                    maximumLineCount: 4
                    elide: Text.ElideRight
                }

                ProgressLine {
                    width: Math.min(parent.width, root.metrics.mediumTileWidth)
                    visible: root.share >= 0
                    metrics: root.metrics
                    share: root.share
                }

                ActionRow {
                    metrics: root.metrics
                    action: root.action
                    icon: root.icon
                    others: root.others
                    room: parent.width
                    focusIndex: root.focusSection < 0 ? root.focusIndex : -1
                    onChosen: index => root.acted(index)
                }
            }
        }
    }

    Rectangle {
        anchors.bottom: parent.bottom
        width: parent.width
        height: root.footHeight
        color: Tokens.bgBase
    }

    Fade {
        anchors.bottom: parent.bottom
        anchors.bottomMargin: root.footHeight
        width: parent.width
        height: root.metrics.hintFade
        visible: !list.atYEnd
    }
}

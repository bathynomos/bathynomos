pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design

// What a page holds, one section under the other, whose lines are made as they come on
// the screen: a library has thousands of titles.
ListView {
    id: root

    required property Metrics metrics
    // Each has a `heading`, its `entries`, which are those of TileRow, of EntryRow or of
    // ActionRow, and its `kind`; a grid has the `shape` of its covers too.
    required property list<var> sections
    // The section and the entry that have the focus; -1 for none, where the list goes back
    // to its start.
    required property int focusSection
    required property int focusIndex
    // What covers the list at its top and at its bottom.
    property real headHeight: 0
    property real footHeight: 0
    // The width of the lists of entries.
    property real entryWidth: width - 2 * metrics.marginX

    enum Kind {
        // Side by side on one line.
        Tiles,
        // One under the other.
        Entries,
        // On as many lines as it takes.
        Grid,
        // What can be done on the page, side by side.
        Actions
    }

    readonly property int columns: metrics.gridColumns(width, metrics.uprightTile, metrics.libraryGap)
    readonly property real cellWidth: metrics.gridTileWidth(width, metrics.uprightTile, metrics.libraryGap)
    // Under a heading, as much as the highest covers ask.
    readonly property real headingRoom: metrics.wordsRoom(1.5 * cellWidth)
    readonly property real headingHeight: metrics.labelLine + headingRoom
    // Each has its `section`, the place there of its `first` entry, and how many it has; a
    // heading has none.
    readonly property var lines: {
        const lines = [];
        for (const [place, section] of Array.from(sections).entries()) {
            const count = section.entries.length;
            const inLine = [SectionList.Tiles, SectionList.Actions].includes(section.kind);
            const each = inLine ? count : section.kind === SectionList.Grid ? columns : 1;
            if (count > 0 && !inLine && section.heading)
                lines.push({
                    section: place,
                    first: 0,
                    count: 0
                });
            for (let first = 0; first < count; first += each)
                lines.push({
                    section: place,
                    first: first,
                    count: Math.min(each, count - first)
                });
        }
        return lines;
    }
    readonly property int focusLine: focusSection < 0 || focusIndex < 0 ? -1 : lines.findIndex(line => line.section === focusSection && focusIndex >= line.first && focusIndex < line.first + line.count)

    // A finger touched an entry.
    signal chosen(section: int, index: int)

    // Whether a finger took the list from where it was put.
    property bool taken: false

    // Where the list is for the line that has the focus to show whole, with the heading over
    // it, or for its start to show.
    function aimed(): real {
        const start = originY - topMargin;
        if (focusLine < 0 || currentItem === null)
            return start;
        const end = Math.max(start, originY + contentHeight + bottomMargin - height);
        const over = sections[focusSection].heading && sections[focusSection].kind !== SectionList.Tiles ? headingHeight : 0;
        const highest = currentItem.y - over - headHeight;
        const lowest = currentItem.y + currentItem.height + metrics.hintFade - (height - footHeight);
        return Math.max(start, Math.min(end, highest, Math.max(lowest, contentY)));
    }

    // A new model puts the list back at its first line, whatever a binding says.
    function follow(): void {
        taken = false;
        currentIndex = focusLine;
        sliding.to = aimed();
        sliding.restart();
    }

    onFocusLineChanged: Qt.callLater(follow)
    onModelChanged: Qt.callLater(follow)
    onMovementStarted: {
        taken = true;
        sliding.stop();
    }
    // The lines get their heights as they come.
    onContentHeightChanged: {
        if (sliding.running)
            follow();
        else if (!taken)
            contentY = aimed();
    }

    NumberAnimation {
        id: sliding

        target: root
        property: "contentY"
        duration: Motion.reduced ? 0 : Tokens.durationSlow
        easing.type: Tokens.easingMove
    }

    topMargin: headHeight
    bottomMargin: footHeight
    boundsBehavior: Flickable.StopAtBounds
    model: lines
    cacheBuffer: Math.max(0, height / 2)
    highlightFollowsCurrentItem: false

    delegate: Item {
        id: line

        required property var modelData
        required property int index

        readonly property var section: root.sections[modelData.section]
        // Room before the next section.
        readonly property real after: root.lines[index + 1]?.section === modelData.section ? 0 : root.metrics.space5

        width: root.width
        height: content.height + after
        z: index === root.focusLine ? 1 : 0

        Loader {
            id: content

            width: parent.width
            sourceComponent: {
                if (line.modelData.count === 0)
                    return heading;
                switch (line.section.kind) {
                case SectionList.Tiles:
                    return tiles;
                case SectionList.Grid:
                    return cells;
                case SectionList.Actions:
                    return actions;
                default:
                    return entry;
                }
            }
        }

        Component {
            id: actions

            Item {
                implicitHeight: acts.height

                ActionRow {
                    id: acts

                    x: root.metrics.marginX
                    metrics: root.metrics
                    action: line.section.entries[0].text
                    icon: line.section.entries[0].icon
                    others: line.section.entries.slice(1)
                    room: root.width - 2 * x
                    focusIndex: line.index === root.focusLine ? root.focusIndex : -1
                    onChosen: index => root.chosen(line.modelData.section, index)
                }
            }
        }

        Component {
            id: heading

            UiText {
                leftPadding: root.metrics.marginX
                rightPadding: root.metrics.marginX
                bottomPadding: root.headingRoom
                metrics: root.metrics
                textStyle: UiText.Label
                text: line.section.heading
                elide: Text.ElideRight
            }
        }

        Component {
            id: tiles

            TileRow {
                metrics: root.metrics
                heading: line.section.heading
                entries: line.section.entries
                focusIndex: line.index === root.focusLine ? root.focusIndex : -1
                tileHeight: root.metrics.mediaTileMiddle
                named: true
                onChosen: index => root.chosen(line.modelData.section, index)
            }
        }

        Component {
            id: entry

            Item {
                readonly property var about: line.section.entries[line.modelData.first]

                implicitHeight: row.implicitHeight

                EntryRow {
                    id: row

                    // Its words are under the heading, and its frame around them.
                    x: root.metrics.marginX - root.metrics.rowPadding
                    width: root.entryWidth + 2 * root.metrics.rowPadding
                    metrics: root.metrics
                    name: parent.about.name
                    by: parent.about.by ?? ""
                    value: parent.about.value ?? ""
                    cover: parent.about.cover ?? ""
                    focused: line.index === root.focusLine
                    onChosen: root.chosen(line.modelData.section, line.modelData.first)
                }
            }
        }

        Component {
            id: cells

            Row {
                leftPadding: root.metrics.marginX
                bottomPadding: root.metrics.space4
                spacing: root.metrics.libraryGap

                Repeater {
                    model: line.modelData.count

                    Column {
                        id: cell

                        required property int index

                        readonly property int place: line.modelData.first + index
                        readonly property var about: line.section.entries[place]

                        z: tile.z
                        spacing: root.metrics.wordsRoom(tile.height)

                        MediaTile {
                            id: tile

                            width: root.cellWidth
                            height: Math.round(width / line.section.shape)
                            metrics: root.metrics
                            name: cell.about.name
                            cover: cell.about.cover ?? ""
                            share: cell.about.share ?? -1
                            focused: line.index === root.focusLine && cell.place === root.focusIndex
                            onChosen: root.chosen(line.modelData.section, cell.place)
                        }

                        Column {
                            width: tile.width

                            UiText {
                                width: parent.width
                                metrics: root.metrics
                                textStyle: UiText.Caption
                                text: cell.about.name
                                elide: Text.ElideRight
                            }

                            UiText {
                                width: parent.width
                                metrics: root.metrics
                                textStyle: UiText.Caption
                                color: Tokens.textTertiary
                                text: cell.about.by ?? ""
                                elide: Text.ElideRight
                            }
                        }
                    }
                }
            }
        }
    }
}

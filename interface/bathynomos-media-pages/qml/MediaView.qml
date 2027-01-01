pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Media

// Multimedia, over the whole of its window: the home, the page of a medium and that of a
// title, which are all made beforehand and keep their place.
Item {
    id: root

    required property MediaSpace space
    required property Metrics metrics

    readonly property bool upright: height > width
    readonly property Page page: [home, medium, title][space.shown]
    readonly property var names: [qsTr("Films"), qsTr("Series"), qsTr("Music"), qsTr("Podcasts"), qsTr("Books and comics")]
    readonly property var icons: ["film-strip", "monitor-play", "music-notes", "microphone", "book-open"]
    // Of their covers.
    readonly property var shapes: [2 / 3, 2 / 3, 1, 1, 0.71]

    // The section of a page that is about this, and an empty one where there is none.
    function section(sections, heading) {
        return sections.find(section => section.heading === heading) ?? {
            entries: []
        };
    }

    function shaped(entries) {
        return Array.from(entries, entry => Object.assign({
                shape: shapes[entry.medium]
            }, entry));
    }

    function heading(section): string {
        switch (section.heading) {
        case MediaSpace.Resumed:
            return qsTr("Continue");
        case MediaSpace.Next:
            return qsTr("Up next");
        case MediaSpace.New:
            return qsTr("New");
        case MediaSpace.All:
            return [qsTr("All films"), qsTr("All series"), qsTr("All the music"), qsTr("All podcasts"), qsTr("All books and comics")][space.openMedium];
        case MediaSpace.Alike:
            return qsTr("More like this");
        default:
            return "";
        }
    }

    // What SectionList takes.
    function listed(sections, kindOf) {
        return Array.from(sections, section => ({
                    heading: heading(section),
                    kind: kindOf(section),
                    shape: shapes[section.entries[0].medium],
                    entries: shaped(section.entries)
                }));
    }

    function verb(medium): string {
        switch (medium) {
        case MediaSpace.Music:
        case MediaSpace.Podcasts:
            return qsTr("Listen");
        case MediaSpace.Books:
            return qsTr("Read");
        default:
            return qsTr("Play");
        }
    }

    component Page: Item {
        // What the main button does here.
        property string accept: qsTr("Open")

        anchors.fill: parent
        visible: root.page === this
    }

    Rectangle {
        anchors.fill: parent
        color: Tokens.bgBase
    }

    Page {
        id: home

        readonly property var sections: Array.from(root.space.home)
        readonly property var started: root.section(sections, MediaSpace.Resumed).entries
        readonly property var fresh: root.section(sections, MediaSpace.New).entries
        readonly property var ways: root.section(sections, MediaSpace.Media).entries
        readonly property int focused: sections[root.space.homeFocus.x]?.heading ?? -1

        // The place of a line of the page among the sections, where an empty one is not.
        function place(line: int): int {
            const heading = [MediaSpace.Resumed, MediaSpace.New, MediaSpace.Media][line];
            return sections.findIndex(section => section.heading === heading);
        }

        accept: focused === MediaSpace.Resumed ? qsTr("Continue") : qsTr("Open")

        HomePage {
            anchors.fill: parent
            metrics: root.metrics
            started: root.shaped(home.started)
            fresh: root.shaped(home.fresh)
            media: Array.from(home.ways, way => ({
                        name: root.names[way.medium],
                        icon: root.icons[way.medium],
                        covers: way.covers
                    }))
            focusLine: [MediaSpace.Resumed, MediaSpace.New, MediaSpace.Media].indexOf(home.focused)
            focusIndex: root.space.homeFocus.y
            onChosen: (line, index) => root.space.touch(home.place(line), index)
            onHeld: (line, index) => root.space.hold(home.place(line), index)
        }
    }

    Page {
        id: medium

        accept: [MediaSpace.Resumed, MediaSpace.Next].includes(root.space.medium[root.space.mediumFocus.x]?.heading) ? qsTr("Continue") : qsTr("Open")

        MediumPage {
            id: entries

            anchors.fill: parent
            metrics: root.metrics
            sections: root.listed(root.space.medium, section => section.heading === MediaSpace.All ? SectionList.Grid : section.heading === MediaSpace.New ? SectionList.Entries : SectionList.Tiles)
            focusSection: root.space.mediumFocus.x
            focusIndex: root.space.mediumFocus.y
            onChosen: (section, index) => root.space.touch(section, index)
            onHeld: (section, index) => root.space.hold(section, index)
        }

        Tabs {
            x: root.metrics.marginX
            y: root.metrics.tabBarTop
            width: parent.width - 2 * x
            metrics: root.metrics
            buttonLabels: root.space.buttonLabels
            labels: Array.from(root.space.media, medium => root.names[medium])
            current: Array.from(root.space.media).indexOf(root.space.openMedium)
            takesTouch: true
            onTapped: (finger, index) => root.space.goTo(root.space.media[index])
        }
    }

    Page {
        id: title

        readonly property var about: root.space.about
        readonly property var sections: Array.from(root.space.title)
        readonly property bool acts: root.space.titleFocus.x <= 0

        accept: root.verb(about.medium)

        TitlePage {
            anchors.fill: parent
            metrics: root.metrics
            name: title.about.name ?? ""
            facts: title.about.facts ?? ""
            summary: title.about.summary ?? ""
            cover: title.about.cover ?? ""
            action: root.verb(title.about.medium)
            icon: title.about.medium === MediaSpace.Books ? "book-open" : "play"
            others: []
            sections: root.listed(title.sections.slice(1), section => [MediaSpace.Music, MediaSpace.Podcasts].includes(title.about.medium) ? SectionList.Entries : SectionList.Tiles)
            focusSection: root.space.titleFocus.x - 1
            focusIndex: root.space.titleFocus.y
            onActed: index => root.space.touch(0, index)
            onChosen: (section, index) => root.space.touch(section + 1, index)
            onHeld: (section, index) => root.space.hold(section + 1, index)
        }
    }

    FrameAnimation {
        running: root.space.ticking
        onTriggered: root.space.tick()
    }

    Binding {
        target: root.space
        property: "columns"
        value: root.page === home ? (root.upright ? 2 : Math.max(1, home.ways.length)) : entries.columns
    }

    HintBar {
        anchors.right: parent.right
        anchors.rightMargin: root.metrics.marginX
        metrics: root.metrics
        buttonLabels: root.space.buttonLabels
        confirmsRight: root.space.confirmsRight
        takesTouch: true
        hints: [
            {
                button: HintBar.Back,
                label: qsTr("Back")
            },
            {
                button: HintBar.Accept,
                label: root.page.accept
            }
        ]
        onBackTapped: root.space.goBack()
    }
}

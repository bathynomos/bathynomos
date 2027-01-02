pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Media

// What is heard: its cover, what comes next, and the controls under them, which are where
// those of a book and of a film are.
Item {
    id: root

    required property MediaSpace space
    required property Metrics metrics

    readonly property var view: space.sound
    readonly property bool upright: height > width
    readonly property int face: view.face ?? MediaSpace.CoverFace
    readonly property bool bare: face === MediaSpace.CoverFace
    readonly property bool sings: face === MediaSpace.WordsFace
    readonly property bool chooses: [MediaSpace.SpeedFace, MediaSpace.TimerFace].includes(face)
    readonly property int focusIndex: view.focus ?? -1
    readonly property var buttons: Array.from(view.buttons ?? [])
    // Those that play are at the left, and the others at the right.
    readonly property int moving: buttons.filter(button => [MediaSpace.Shuffle, MediaSpace.PreviousPart, MediaSpace.PlayOrPause, MediaSpace.NextPart, MediaSpace.Repeat].includes(button)).length
    readonly property string chapter: view.chapterName || numbered(view.chapter ?? 0)
    // What the main button does, and that of back.
    readonly property string accept: {
        switch (face) {
        case MediaSpace.WordsFace:
            return view.onLine ? qsTr("Play from here") : toggles;
        case MediaSpace.QueueFace:
            return view.onRemoval ? qsTr("Remove") : qsTr("Play");
        case MediaSpace.ChaptersFace:
            return qsTr("Play from here");
        case MediaSpace.SpeedFace:
        case MediaSpace.TimerFace:
            return qsTr("Choose");
        default:
            return focusIndex < 0 ? toggles : label(buttons[focusIndex]);
        }
    }
    readonly property string back: bare ? qsTr("Back") : qsTr("Close")
    readonly property string toggles: view.playing ? qsTr("Pause") : qsTr("Play")

    function numbered(chapter: int): string {
        //: %1 is the number of a chapter of a book that is listened to.
        return qsTr("Chapter %1").arg(Words.number(chapter + 1));
    }

    function label(button: int): string {
        switch (button) {
        case MediaSpace.Shuffle:
            return qsTr("Shuffle");
        case MediaSpace.PreviousPart:
            //: The song, or the chapter, before this one.
            return qsTr("Previous");
        case MediaSpace.PlayOrPause:
            return toggles;
        case MediaSpace.NextPart:
            //: The song, or the chapter, after this one.
            return qsTr("Next");
        case MediaSpace.Repeat:
            //: The same song again and again, or the whole queue.
            return view.repeatsOne ? qsTr("Repeat one") : qsTr("Repeat");
        case MediaSpace.ShowWords:
            //: The words of a song.
            return qsTr("Lyrics");
        case MediaSpace.ShowQueue:
            return qsTr("Up next");
        case MediaSpace.ShowChapters:
            return qsTr("Chapters");
        case MediaSpace.ChooseSpeed:
            return Words.speed(view.speed ?? 1);
        case MediaSpace.ChooseTimer:
            //: Stops the sound by itself for someone who falls asleep.
            return view.wait === undefined ? qsTr("Sleep timer") : Words.minutes(view.wait);
        default:
            return "";
        }
    }

    function icon(button: int): string {
        switch (button) {
        case MediaSpace.Shuffle:
            return "shuffle";
        case MediaSpace.PreviousPart:
            return "skip-back";
        case MediaSpace.PlayOrPause:
            return view.playing ? "pause" : "play";
        case MediaSpace.NextPart:
            return "skip-forward";
        case MediaSpace.Repeat:
            return view.repeatsOne ? "repeat-once" : "repeat";
        case MediaSpace.ShowWords:
            return "microphone-stage";
        case MediaSpace.ShowQueue:
            return "queue";
        case MediaSpace.ShowChapters:
            return "list-bullets";
        case MediaSpace.ChooseSpeed:
            return "gauge";
        default:
            return "moon";
        }
    }

    // What an entry of the list is called.
    function named(entry: var, index: int): string {
        if (face === MediaSpace.SpeedFace)
            return Words.speed(entry.speed ?? 1);
        if (face === MediaSpace.TimerFace) {
            if (entry.minutes !== undefined)
                return Words.minutes(entry.minutes);
            return entry.atChapter ? qsTr("At the end of the chapter") : qsTr("Never");
        }
        return entry.name || numbered(index);
    }

    component Side: ActionRow {
        // The first of its buttons among all.
        property int start: 0
        property int count: 0

        metrics: root.metrics
        action: ""
        icon: ""
        room: (parent.width - root.metrics.space5) / 2
        others: root.buttons.slice(start, start + count).map(button => ({
                    icon: root.icon(button),
                    text: root.label(button),
                    on: button === MediaSpace.Shuffle && root.view.shuffled || button === MediaSpace.Repeat && root.view.repeats || button === MediaSpace.ChooseTimer && root.view.wait !== undefined
                }))
        focusIndex: !root.bare || root.focusIndex < start || root.focusIndex >= start + count ? -1 : root.focusIndex - start + 1
        onChosen: index => root.space.touchSound(start + index - 1)
    }

    transform: Nudge {
        id: push

        metrics: root.metrics
    }

    Connections {
        target: root.space
        enabled: root.visible

        function onNudged(direction) {
            push.play(direction);
        }
    }

    Rectangle {
        anchors.fill: parent
        color: Tokens.bgBase
    }

    Item {
        id: above

        readonly property real side: root.upright ? Math.min(width, height) : Math.min(height, 0.4 * width)

        x: root.metrics.marginX
        y: root.metrics.marginTop
        width: parent.width - 2 * x
        height: column.y - y - root.metrics.space5

        // Upright, what is listed takes its place.
        Rectangle {
            id: cover

            x: root.upright ? (parent.width - width) / 2 : 0
            y: root.upright ? (parent.height - height) / 2 : 0
            width: above.side
            height: width
            visible: !root.upright || root.bare
            radius: root.metrics.radiusMedium
            color: Tokens.bgElevated

            Icon {
                anchors.centerIn: parent
                visible: !art.covered
                size: root.metrics.emptyStateIcon
                name: root.view.isBook ? "headphones" : "music-notes"
                color: Tokens.textSecondary
            }

            CoverArt {
                id: art

                anchors.fill: parent
                visible: covered
                cover: root.view.cover ?? ""
                leftRadius: cover.radius
                rightRadius: cover.radius
            }
        }

        Item {
            id: beside

            x: root.upright ? 0 : cover.width + root.metrics.space6
            width: parent.width - x
            height: parent.height
            visible: !root.upright || !root.bare

            UiText {
                id: heading

                x: root.metrics.rowPadding
                width: parent.width - 2 * x
                visible: !root.sings && list.count > 0
                metrics: root.metrics
                textStyle: UiText.Label
                color: Tokens.textSecondary
                text: {
                    switch (root.face) {
                    case MediaSpace.SpeedFace:
                        //: How fast a book is read aloud.
                        return qsTr("Speed");
                    case MediaSpace.TimerFace:
                        return qsTr("Stop the sound");
                    default:
                        return root.view.isBook ? qsTr("Chapters") : qsTr("Up next");
                    }
                }
            }

            ListView {
                id: list

                anchors.fill: parent
                anchors.topMargin: heading.height + root.metrics.space3
                visible: !root.sings
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                model: root.sings ? [] : root.space.soundEntries

                // The entry to keep in sight, which another model would forget.
                readonly property int followed: root.bare ? root.view.chapter ?? 0 : root.focusIndex

                function follow(): void {
                    currentIndex = followed;
                }

                onFollowedChanged: follow()
                onModelChanged: Qt.callLater(() => {
                    follow();
                    positionViewAtIndex(currentIndex, ListView.Contain);
                })
                highlightMoveDuration: Motion.reduced ? 0 : Tokens.durationBase
                highlightRangeMode: ListView.ApplyRange
                preferredHighlightBegin: root.metrics.rowHeight
                preferredHighlightEnd: height - root.metrics.rowHeight

                delegate: EntryRow {
                    id: row

                    required property int index
                    required property var modelData

                    readonly property bool focusedHere: !root.bare && index === root.focusIndex
                    readonly property bool taken: root.face === MediaSpace.QueueFace

                    width: ListView.view.width
                    metrics: root.metrics
                    name: root.named(modelData, index)
                    by: !modelData.by || modelData.by === root.view.by ? "" : modelData.by
                    value: modelData.length === undefined ? "" : Words.time(modelData.length)
                    marked: root.view.isBook === true && !root.chooses && index === root.view.chapter
                    tail: taken ? out.width + root.metrics.space3 : 0
                    focused: focusedHere && !root.view.onRemoval
                    onChosen: {
                        // A finger opens the list where it is only shown.
                        if (root.bare)
                            root.space.touchSound(root.buttons.indexOf(root.view.isBook ? MediaSpace.ShowChapters : MediaSpace.ShowQueue));
                        else
                            root.space.touchSoundEntry(index);
                    }

                    SystemButton {
                        id: out

                        anchors.right: parent.right
                        anchors.rightMargin: root.metrics.rowPadding
                        anchors.verticalCenter: parent.verticalCenter
                        width: root.metrics.profileButton
                        visible: row.taken
                        metrics: root.metrics
                        icon: "x"
                        iconSize: root.metrics.chevronSize
                        outlined: false
                        labelled: false
                        focused: row.focusedHere && root.view.onRemoval === true

                        Tap {
                            metrics: root.metrics
                            onTapped: root.space.takeOut(row.index)
                        }
                    }
                }
            }

            UiText {
                x: root.metrics.rowPadding
                visible: root.face === MediaSpace.QueueFace && list.count === 0
                metrics: root.metrics
                color: Tokens.textSecondary
                //: The queue of songs is empty.
                text: qsTr("Nothing comes next")
            }

            ListView {
                id: words

                anchors.fill: parent
                visible: root.sings
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                model: root.sings ? root.space.soundEntries : []

                readonly property int followed: root.sings ? root.focusIndex : -1

                function follow(): void {
                    currentIndex = followed;
                }

                onFollowedChanged: follow()
                onModelChanged: Qt.callLater(() => {
                    follow();
                    positionViewAtIndex(currentIndex, ListView.Contain);
                })
                highlightMoveDuration: Motion.reduced ? 0 : Tokens.durationSlow
                highlightRangeMode: ListView.ApplyRange
                preferredHighlightBegin: height / 3
                preferredHighlightEnd: height / 2

                delegate: UiText {
                    id: line

                    required property int index
                    required property string modelData

                    readonly property bool lit: root.view.onLine ? index === root.focusIndex : !root.view.timed || index === root.view.sung

                    width: ListView.view.width
                    topPadding: root.metrics.space3
                    bottomPadding: topPadding
                    metrics: root.metrics
                    textStyle: UiText.Heading
                    wrapMode: Text.Wrap
                    color: lit ? Tokens.textPrimary : Tokens.textDisabled
                    text: modelData

                    TapHandler {
                        acceptedDevices: PointerDevice.TouchScreen
                        onTapped: root.space.touchSoundEntry(line.index)
                    }
                }
            }

            Fade {
                anchors.bottom: parent.bottom
                width: parent.width
                height: root.metrics.hintFade
                visible: !(root.sings ? words : list).atYEnd
            }
        }
    }

    Column {
        id: column

        x: root.metrics.marginX
        y: root.metrics.contentBottom - height - root.metrics.space3
        width: root.width - 2 * x
        spacing: root.metrics.space3

        UiText {
            width: parent.width
            metrics: root.metrics
            textStyle: UiText.Title
            elide: Text.ElideRight
            text: root.view.name ?? ""
        }

        UiText {
            width: parent.width
            visible: text !== ""
            metrics: root.metrics
            textStyle: UiText.Label
            color: Tokens.textSecondary
            elide: Text.ElideRight
            text: [root.view.by, root.view.isBook ? root.chapter : root.view.album].filter(part => part).join(" · ")
        }

        SeekBar {
            id: bar

            // A song is short for the length of the bar.
            readonly property int steps: 5

            width: parent.width
            metrics: root.metrics
            value: Math.round(root.space.soundPlace * steps)
            last: Math.max(1, Math.round((root.view.length ?? 0) * steps))
            focused: root.bare && root.focusIndex < 0
            onChosen: place => root.space.seekSound(place / last)
        }

        Item {
            width: parent.width
            height: reached.height

            UiText {
                id: reached

                metrics: root.metrics
                textStyle: UiText.Caption
                text: Words.place((bar.sought < 0 ? bar.value : bar.sought) / bar.steps)
            }

            UiText {
                anchors.right: parent.right
                metrics: root.metrics
                textStyle: UiText.Caption
                text: {
                    const length = Words.time(root.view.length ?? 0);
                    if (root.view.left === undefined)
                        return length;
                    if (root.view.isEpisode)
                        //: %1 is how long a chapter of an episode is, and %2 what is left of the episode, such as "42 min".
                        return qsTr("%1 · %2 left in the episode").arg(length).arg(Words.minutes(root.view.left));
                    //: %1 is how long the chapter of a book is, and %2 what is left of the book, such as "3 h 12 min".
                    return qsTr("%1 · %2 left in the book").arg(length).arg(Words.minutes(root.view.left));
                }
            }
        }

        Item {
            width: parent.width
            height: Math.max(moves.height, changes.height)

            Side {
                id: moves

                pair: changes
                count: root.moving
            }

            Side {
                id: changes

                pair: moves
                anchors.right: parent.right
                start: root.moving
                count: root.buttons.length - root.moving
            }
        }
    }
}

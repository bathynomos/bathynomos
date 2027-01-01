pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Media

// Where the viewer is in the film, and what can be done with it, over its picture.
Item {
    id: root

    required property MediaSpace space
    required property Metrics metrics

    readonly property var view: space.film
    readonly property bool upright: height > width
    readonly property int face: view.face ?? MediaSpace.BareFace
    readonly property bool open: face !== MediaSpace.BareFace
    readonly property bool searching: face === MediaSpace.SearchFace
    // With the buttons, which has the pictures of the other places. A finger has one over
    // it, and leaves the film to be seen.
    readonly property bool browsing: searching && !view.held
    readonly property bool tracks: [MediaSpace.SubtitlesFace, MediaSpace.SecondSubtitlesFace, MediaSpace.VoicesFace].includes(face)
    readonly property bool lists: tracks || face === MediaSpace.EpisodesFace
    // The controls have closed over a film that still waits.
    readonly property bool resting: view.paused === true && !open
    readonly property int focusIndex: view.focus ?? -1
    readonly property var buttons: Array.from(view.buttons ?? [])
    // Those that move in the film and out of it are at the left.
    readonly property int moving: buttons.filter(button => ![MediaSpace.ChooseSubtitles, MediaSpace.ChooseVoices].includes(button)).length
    readonly property string toggles: view.paused ? qsTr("Play") : qsTr("Pause")
    readonly property string accept: {
        switch (face) {
        case MediaSpace.SearchFace:
            //: Plays the film from the place that was looked for.
            return qsTr("Play from here");
        case MediaSpace.EpisodesFace:
            return qsTr("Play");
        case MediaSpace.ButtonsFace:
            return focusIndex < 0 ? toggles : label(buttons[focusIndex]);
        default:
            return qsTr("Choose");
        }
    }

    function label(button: int): string {
        switch (button) {
        case MediaSpace.SkipIntro:
            return qsTr("Skip intro");
        case MediaSpace.StartOver:
            //: Plays the film again from its beginning.
            return qsTr("Restart");
        case MediaSpace.NextEpisode:
            return qsTr("Next episode");
        case MediaSpace.ShowEpisodes:
            return qsTr("Episodes");
        case MediaSpace.ChooseSubtitles:
            return qsTr("Subtitles");
        case MediaSpace.ChooseVoices:
            //: The voices of a film, in the languages that it speaks.
            return qsTr("Voices");
        default:
            return toggles;
        }
    }

    function icon(button: int): string {
        switch (button) {
        case MediaSpace.SkipIntro:
            return "caret-right";
        case MediaSpace.StartOver:
            return "arrow-counter-clockwise";
        case MediaSpace.NextEpisode:
            return "skip-forward";
        case MediaSpace.ShowEpisodes:
            return "cards-three";
        case MediaSpace.ChooseSubtitles:
            return "subtitles";
        case MediaSpace.ChooseVoices:
            return "waveform";
        default:
            return view.paused ? "play" : "pause";
        }
    }

    component Side: ActionRow {
        // The first of its buttons among all.
        property int start: 0
        property int count: 0

        metrics: root.metrics
        overPicture: true
        action: ""
        icon: ""
        // What the other side leaves, and half at least.
        room: Math.max((parent.width - root.metrics.space5) / 2, parent.width - root.metrics.space5 - pair.fullWidth)
        others: root.buttons.slice(start, start + count).map(button => ({
                    icon: root.icon(button),
                    text: root.label(button)
                }))
        focusIndex: root.face !== MediaSpace.ButtonsFace || root.focusIndex < start || root.focusIndex >= start + count ? -1 : root.focusIndex - start + 1
        onChosen: index => root.space.touchFilmButton(start + index - 1)
    }

    component Shade: Rectangle {
        required property bool shown

        anchors.fill: parent
        opacity: shown ? 1 : 0

        Behavior on opacity {
            NumberAnimation {
                duration: Motion.reduced ? 0 : Tokens.durationBase
            }
        }
    }

    // Its outer thirds are its sides.
    TapHandler {
        acceptedDevices: PointerDevice.TouchScreen
        gesturePolicy: TapHandler.ReleaseWithinBounds
        onTapped: point => root.space.touchFilm(Math.trunc(point.position.x * 3 / root.width) - 1)
    }

    // The film stays bright enough to be seen, and the words readable on any picture.
    Shade {
        shown: root.open || root.resting
        gradient: Gradient {
            GradientStop {
                position: 0
                color: Qt.alpha(Tokens.bgBase, 0)
            }
            GradientStop {
                position: 0.4
                color: Qt.alpha(Tokens.bgBase, 0)
            }
            GradientStop {
                position: 0.7
                color: Qt.alpha(Tokens.bgBase, 0.75)
            }
            GradientStop {
                position: 1
                color: Qt.alpha(Tokens.bgBase, 0.96)
            }
        }
    }

    // What is listed is read on a darker one.
    Shade {
        shown: root.lists || root.searching
        color: Tokens.scrim
    }

    Column {
        id: column

        x: root.metrics.marginX
        y: root.metrics.contentBottom - height - root.metrics.space3
        width: root.width - 2 * x
        spacing: root.metrics.space3
        opacity: root.open || root.resting ? 1 : 0
        visible: opacity > 0
        enabled: root.open && !root.view.awaitsTap

        Behavior on opacity {
            NumberAnimation {
                duration: Motion.reduced ? 0 : root.open ? Tokens.durationBase : Tokens.durationLeave
            }
        }

        FilmMoments {
            x: -column.x
            width: root.width
            visible: root.browsing
            space: root.space
            metrics: root.metrics
        }

        TileRow {
            x: -column.x
            width: root.width
            visible: root.face === MediaSpace.EpisodesFace
            metrics: root.metrics
            heading: qsTr("Episodes")
            tileHeight: root.metrics.playerStrip
            named: true
            focusIndex: visible ? root.focusIndex : -1
            entries: visible ? Array.from(root.space.filmEntries, episode => ({
                        name: Words.name(episode),
                        cover: episode.cover,
                        shape: 16 / 9
                    })) : []
            onChosen: index => root.space.touchFilmEntry(index)
            onMoved: root.space.scrollFilmEntries()
        }

        UiText {
            width: parent.width - (root.tracks ? list.width + root.metrics.space5 : 0)
            visible: !root.browsing && root.face !== MediaSpace.EpisodesFace && !(root.tracks && root.upright)
            opacity: root.view.held ? 0 : 1
            metrics: root.metrics
            textStyle: UiText.Title
            elide: Text.ElideRight
            text: root.view.episode === undefined ? root.view.name ?? "" : root.view.by
        }

        UiText {
            width: parent.width - (root.tracks ? list.width + root.metrics.space5 : 0)
            visible: text !== "" && !root.browsing && root.face !== MediaSpace.EpisodesFace && !(root.tracks && root.upright)
            opacity: root.view.held ? 0 : 1
            metrics: root.metrics
            textStyle: UiText.Label
            color: Tokens.textSecondary
            elide: Text.ElideRight
            text: [
                // An episode may have a number only.
                root.view.episode === undefined ? "" : [Words.placed(root.view), root.view.name].filter(part => part).join(" · "),
                root.resting ? qsTr("Paused") : "",
                //: The film does not speak the language that the viewer likes, %1, written as in the middle of a sentence.
                root.view.missingVoices === undefined ? "" : qsTr("Not available in %1").arg(root.view.missingVoices)].filter(part => part).join(" · ")
        }

        SeekBar {
            id: bar

            // A short film is short for the length of the bar.
            readonly property int steps: 5

            width: parent.width
            visible: !root.resting
            enabled: root.view.seekable === true
            metrics: root.metrics
            value: Math.round((root.searching ? root.view.target : root.space.filmPlace) * steps)
            last: Math.max(1, Math.round((root.view.length ?? 0) * steps))
            // Where the film goes on without the search, or what the last jump left.
            mark: Math.round((root.searching ? root.space.filmPlace : root.view.mark ?? -1) * steps)
            // The first starts with the film.
            parts: Array.from(root.view.scenes ?? []).slice(1).map(start => Math.round(start * steps))
            focused: root.browsing || root.face === MediaSpace.ButtonsFace && root.focusIndex < 0
            onSoughtChanged: {
                if (sought >= 0)
                    root.space.seekFilm(sought / steps);
            }
            onChosen: root.space.arriveInFilm(true)
            onCanceled: root.space.arriveInFilm(false)
        }

        Item {
            width: parent.width
            height: reached.height
            visible: bar.visible

            UiText {
                id: reached

                metrics: root.metrics
                textStyle: UiText.Caption
                text: Words.place(Math.floor(bar.value / bar.steps))
            }

            UiText {
                anchors.right: parent.right
                visible: root.view.length > 0
                metrics: root.metrics
                textStyle: UiText.Caption
                //: How much of a film is left, such as "12 min".
                text: qsTr("%1 left").arg(Words.minutes(Math.max(1, Math.round((bar.last - bar.value) / bar.steps / 60))))
            }
        }

        Item {
            width: parent.width
            height: Math.max(moves.height, changes.height)
            visible: bar.visible && !root.browsing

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

    FilmTracks {
        id: list

        x: root.width - root.metrics.marginX - width
        y: column.y + bar.y - height - root.metrics.space4
        width: Math.min(root.metrics.overlayPanelWidth, column.width)
        // What is over the bar.
        room: column.y + bar.y - root.metrics.space4 - root.metrics.marginTop
        visible: root.tracks
        space: root.space
        metrics: root.metrics
    }

    // Above the finger that looks for another place.
    Column {
        x: Math.max(root.metrics.marginX, Math.min(column.x + bar.gone - width / 2, root.width - root.metrics.marginX - width))
        y: column.y + bar.y - height - root.metrics.space4
        visible: root.view.held === true
        spacing: root.metrics.space3

        Moment {
            height: root.metrics.playerStripFocus
            width: height * root.view.momentShape
            visible: root.view.moments > 0
            space: root.space
            metrics: root.metrics
            index: root.view.moment ?? -1
        }

        UiText {
            anchors.horizontalCenter: parent.horizontalCenter
            metrics: root.metrics
            textStyle: UiText.Label
            text: Words.moment(root.view)
        }
    }

    // How far two taps went.
    UiText {
        readonly property int skipped: root.view.skipped ?? 0

        x: (skipped < 0 ? root.width / 6 : root.width - root.width / 6) - width / 2
        anchors.verticalCenter: parent.verticalCenter
        visible: skipped !== 0
        metrics: root.metrics
        textStyle: UiText.Title
        style: Text.Outline
        styleColor: Tokens.scrim
        //: How many seconds a film goes back or on, with its sign, such as "+20 s".
        text: qsTr("%1 s").arg((skipped < 0 ? "−" : "+") + Words.number(Math.abs(skipped)))
    }
}

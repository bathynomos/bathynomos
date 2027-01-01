pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Media

// The voices or the subtitles that the viewer can choose.
ListView {
    id: root

    required property MediaSpace space
    required property Metrics metrics
    // The height that it can take.
    required property real room

    readonly property var view: space.film
    readonly property bool voices: view.face === MediaSpace.VoicesFace
    readonly property int most: Math.max(1, Math.min(5, Math.floor(room / metrics.rowHeight)))
    // The line to keep in sight, which another model would forget.
    readonly property int followed: visible ? view.focus ?? -1 : -1

    function follow(): void {
        currentIndex = followed;
    }

    function capitalized(text: string): string {
        return text.charAt(0).toLocaleUpperCase() + text.slice(1);
    }

    function named(track: var): string {
        switch (track.kind) {
        case MediaSpace.NoTrack:
            if (view.face === MediaSpace.SecondSubtitlesFace)
                //: Only one language of subtitles is shown.
                return qsTr("No second language");
            //: No subtitles are shown.
            return qsTr("Off");
        case MediaSpace.SecondLanguage:
            //: Opens the list of the subtitles that show at the top of the picture, with the others at the bottom, for two viewers who read different languages.
            return qsTr("Second language");
        case MediaSpace.ClearVoices:
            //: Raises the voices over the music and the noises, and softens the loud scenes, as to watch in the evening.
            return qsTr("Clearer voices");
        case MediaSpace.AllLanguages:
            return qsTr("All languages");
        }
        const language = track.language ?? qsTr("Unknown language");
        const name = capitalized((voices ? voiced(track) : written(track)).arg(language));
        if (!track.title && !track.number)
            return name;
        // Only a number tells it from another.
        if (!track.title)
            //: One of several tracks that are alike: %1 is the language and what the track is for, %2 its number.
            return Words.filled(qsTr("%1 (%2)"), name, Words.number(track.number));
        if (!track.number)
            //: A track of a film: %1 is the language and what the track is for, %2 the name that the file gives it.
            return Words.filled(qsTr("%1, %2"), name, track.title);
        //: One of several tracks that are alike: %1 is the language and what the track is for, %2 the name that the file gives it, %3 its number.
        return Words.filled(qsTr("%1, %2 (%3)"), name, track.title, Words.number(track.number));
    }

    function voiced(track: var): string {
        if (track.impaired)
            return track.original ?
            //: Voices that also tell what is seen, in the language in which a film was made; %1 is this language, written as in the middle of a sentence.
            qsTr("Original: %1, audio description") :
            //: Voices that also tell what is seen; %1 is their language.
            qsTr("%1, audio description");
        if (track.commentary)
            return track.original ?
            //: Voices where the makers of a film comment on it, in the language in which it was made; %1 is this language, written as in the middle of a sentence.
            qsTr("Original: %1, commentary") :
            //: Voices or subtitles where the makers of a film comment on it; %1 is their language.
            qsTr("%1, commentary");
        //: The voices in which a film was made; %1 is their language, written as in the middle of a sentence.
        return track.original ? qsTr("Original: %1") : "%1";
    }

    function written(track: var): string {
        if (track.partial)
            //: Subtitles that only translate what is said in a language other than that of the voices; %1 is their language.
            return qsTr("%1, foreign passages only");
        if (track.impaired)
            //: Subtitles that also describe what is heard; %1 is their language.
            return qsTr("%1, for the hard of hearing");
        if (track.commentary)
            //: Voices or subtitles where the makers of a film comment on it; %1 is their language.
            return qsTr("%1, commentary");
        return "%1";
    }

    function told(track: var): string {
        if (track.kind === MediaSpace.ClearVoices)
            //: The voices are clearer.
            return track.chosen ? qsTr("On") : "";
        if (track.kind === MediaSpace.SecondLanguage)
            return track.chosen ? capitalized(track.language ?? qsTr("Unknown language")) : "";
        switch (track.channels) {
        case 1:
            //: The sound has one channel.
            return qsTr("Mono");
        case 2:
            return qsTr("Stereo");
        case 6:
            return "5.1";
        case 8:
            return "7.1";
        default:
            return "";
        }
    }

    height: Math.min(count, most) * metrics.rowHeight
    clip: true
    boundsBehavior: Flickable.StopAtBounds
    model: visible ? space.filmEntries : []
    onFollowedChanged: follow()
    onModelChanged: Qt.callLater(() => {
        follow();
        positionViewAtIndex(currentIndex, ListView.Contain);
    })
    onMovementStarted: space.scrollFilmEntries()
    onMovementEnded: space.scrollFilmEntries()
    highlightMoveDuration: Motion.reduced ? 0 : Tokens.durationBase
    highlightRangeMode: ListView.ApplyRange
    preferredHighlightBegin: metrics.rowHeight
    preferredHighlightEnd: height - metrics.rowHeight

    delegate: EntryRow {
        required property int index
        required property var modelData

        width: ListView.view.width
        metrics: root.metrics
        name: root.named(modelData)
        value: root.told(modelData)
        marked: modelData.current === true
        mark: "check"
        focused: index === root.followed
        onChosen: root.space.touchFilmEntry(index)
    }
}

import QtQuick
import BathynomOS.Design
import BathynomOS.Media

// A film, and over it what is shown of it.
Item {
    id: root

    required property MediaSpace space
    required property Metrics metrics

    readonly property var view: space.film
    readonly property bool offers: view.next !== undefined || view.offersIntro === true
    // Nothing but the film is there.
    readonly property bool bare: !controls.open && !offers && view.failed !== true
    readonly property string toggles: view.paused ? qsTr("Play") : qsTr("Pause")
    readonly property string accept: {
        if (view.failed)
            return "";
        if (view.face === MediaSpace.BareFace)
            return offer.accept;
        return controls.accept;
    }
    readonly property string back: {
        if (view.face === MediaSpace.SearchFace)
            return qsTr("Cancel");
        if (controls.lists)
            return view.face === MediaSpace.SecondSubtitlesFace ? qsTr("Back") : qsTr("Close");
        //: Hides the buttons that are over a film.
        return controls.open ? qsTr("Hide") : qsTr("Back");
    }

    function fit(): void {
        space.fitFilm(width * Screen.devicePixelRatio, height * Screen.devicePixelRatio);
    }

    onWidthChanged: fit()
    onHeightChanged: fit()

    Connections {
        target: Qt.application

        function onStateChanged() {
            if (Qt.application.state < Qt.ApplicationInactive)
                root.space.suspendFilm();
        }
    }

    Rectangle {
        anchors.fill: parent
        color: Tokens.screenBlack
    }

    FilmPicture {
        anchors.fill: parent
        screen: root.space.filmScreen
        visible: root.view.visible === true
    }

    Waiting {
        anchors.centerIn: parent
        metrics: root.metrics
        expected: root.view.waiting === true && !root.view.failed
    }

    UiText {
        anchors.centerIn: parent
        width: parent.width - 2 * root.metrics.marginX
        visible: root.view.failed === true
        metrics: root.metrics
        textStyle: UiText.Heading
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.Wrap
        text: qsTr("This video cannot be played")
    }

    FilmControls {
        id: controls

        anchors.fill: parent
        space: root.space
        metrics: root.metrics
    }

    FilmOffer {
        id: offer

        anchors.fill: parent
        space: root.space
        metrics: root.metrics
    }
}

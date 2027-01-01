import QtQuick
import BathynomOS.Design
import BathynomOS.Media

// The picture of a page. While a finer one comes, the one before stays.
Item {
    id: root

    required property Metrics metrics
    // Its address, without the width; empty for none.
    required property string picture
    // How wide it is on the screen, in pixels of the screen.
    required property int wide
    // Some of its rows, or the ink of a text, as `gallery.rs` of the books reads them.
    property string details
    // What it is a page of, where its picture may be made anew: the one before stays until
    // then.
    property string place
    // Whether it is about to be seen: the others take no memory.
    property bool near: true

    property string shownPicture
    property string shownPlace

    // It could not be read, and nothing came since.
    property bool isMissing: false

    function load(): void {
        if (picture !== shownPicture) {
            // Nor the page that was here before.
            if (place === "" || place !== shownPlace || picture === "")
                image.source = "";
            isMissing = false;
            again.interval = Tokens.retryDelay;
            shownPicture = picture;
            shownPlace = place;
        }
        if (!near)
            image.source = "";
        else if (picture !== "" && wide > 0)
            image.source = picture + wide + details;
    }

    function reload(): void {
        const source = image.source;
        image.source = "";
        image.source = source;
    }

    onVisibleChanged: {
        if (visible && isMissing) {
            again.interval = Tokens.retryDelay;
            reload();
        }
    }
    onPictureChanged: load()
    onWideChanged: load()
    onDetailsChanged: load()
    onNearChanged: load()
    Component.onCompleted: load()

    Image {
        id: image

        anchors.fill: parent
        retainWhileLoading: true
        // The gallery keeps them.
        cache: false
        onStatusChanged: {
            if (status === Image.Ready)
                root.isMissing = false;
        }
    }

    Waiting {
        anchors.centerIn: parent
        metrics: root.metrics
        expected: image.status === Image.Loading && image.implicitWidth === 0 && !root.isMissing
    }

    // Another picture may be on its way already.
    Timer {
        interval: Tokens.durationSlow
        running: image.status === Image.Error
        onTriggered: root.isMissing = true
    }

    // Its server or its drive may come back: it is read again, less and less often.
    Timer {
        id: again

        interval: Tokens.retryDelay
        running: image.status === Image.Error
        onTriggered: {
            interval = Math.min(2 * interval, Tokens.retryDelayMost);
            root.reload();
        }
    }

    Icon {
        anchors.centerIn: parent
        visible: root.isMissing
        name: "warning-circle"
        size: root.metrics.iconSize
        color: Tokens.textSecondary
    }
}

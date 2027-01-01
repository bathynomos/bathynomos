import QtQuick
import BathynomOS.Design
import BathynomOS.Media

// A small picture of a place in the film, empty until it is made.
Rectangle {
    id: root

    required property MediaSpace space
    required property Metrics metrics
    required property int index

    // The one before stays until this one is there.
    function look(): void {
        picture.source = space.momentAt(index);
    }

    radius: metrics.radiusSmall
    color: Tokens.bgElevated
    clip: true
    Component.onCompleted: look()
    onIndexChanged: look()

    Connections {
        target: root.space

        function onMomentMade(moment) {
            if (moment === root.index)
                root.look();
        }
    }

    Image {
        id: picture

        anchors.fill: parent
        asynchronous: true
        cache: false
        retainWhileLoading: true
        fillMode: Image.PreserveAspectCrop
    }
}

import QtQuick
import BathynomOS.Design
import BathynomOS.Media

// What is heard, at the foot of the pages that are open meanwhile.
Item {
    id: root

    required property MediaSpace space
    required property Metrics metrics

    readonly property var view: space.sound

    implicitHeight: metrics.rowArt

    TapHandler {
        acceptedDevices: PointerDevice.TouchScreen
        margin: root.metrics.space3
        onTapped: root.space.showSound()
    }

    CoverArt {
        id: art

        width: height
        height: parent.height
        visible: covered
        cover: root.view.cover ?? ""
        leftRadius: root.metrics.radiusSmall
        rightRadius: root.metrics.radiusSmall
    }

    Column {
        id: column

        x: art.visible ? art.width + root.metrics.space3 : 0
        anchors.verticalCenter: parent.verticalCenter
        width: parent.width - x
        spacing: root.metrics.space2

        UiText {
            width: parent.width
            metrics: root.metrics
            textStyle: UiText.Caption
            elide: Text.ElideRight
            text: [root.view.isBook && root.view.album || root.view.name, root.view.by].filter(part => part).join(" · ")
        }

        ProgressLine {
            width: parent.width
            metrics: root.metrics
            share: root.view.length > 0 ? Math.min(1, root.space.soundPlace / root.view.length) : 0
        }
    }
}

import QtQuick
import BathynomOS.Design

// The cover of a title, in its own shape, with how much of it is behind the player. A
// title without a cover has its name instead.
Rectangle {
    id: root

    required property Metrics metrics
    required property string name
    // Empty for none.
    required property url cover
    // From 0 to 1; negative for a title that is not under way.
    property real share: -1
    property bool focused: false

    readonly property bool covered: art.covered

    // A finger touched it, or stayed on it.
    signal chosen
    signal held

    radius: metrics.radiusMedium
    color: Tokens.bgTile
    z: focused ? 1 : 0
    transform: Lift {
        target: root
        focused: root.focused
        touched: finger.pressed
        focusScale: Tokens.tileFocusScale
    }

    TapHandler {
        id: finger

        acceptedDevices: PointerDevice.TouchScreen
        onTapped: root.chosen()
        onLongPressed: root.held()
    }

    CoverArt {
        id: art

        anchors.fill: parent
        cover: root.cover
        leftRadius: root.radius
        rightRadius: root.radius
    }

    UiText {
        anchors.fill: parent
        anchors.margins: root.metrics.space2
        anchors.bottomMargin: root.share < 0 ? root.metrics.space2 : 2 * root.metrics.space3 + root.metrics.sliderTrack
        visible: !root.covered
        metrics: root.metrics
        textStyle: UiText.Caption
        text: root.name
        horizontalAlignment: Text.AlignHCenter
        verticalAlignment: Text.AlignVCenter
        wrapMode: Text.Wrap
        elide: Text.ElideRight
    }

    // The bar shows on any cover.
    Rectangle {
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        height: root.metrics.hintFade
        visible: root.share >= 0
        bottomLeftRadius: root.radius
        bottomRightRadius: root.radius
        gradient: Gradient {
            GradientStop {
                position: 0
                color: Qt.alpha(Tokens.screenBlack, 0)
            }
            GradientStop {
                position: 1
                color: Tokens.scrim
            }
        }
    }

    Rectangle {
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.margins: root.metrics.space3
        height: root.metrics.sliderTrack
        visible: root.share >= 0
        radius: height / 2
        color: Qt.alpha(Tokens.textOverScrim, 0.35)

        Rectangle {
            width: Math.max(height, parent.width * Math.min(1, root.share))
            height: parent.height
            visible: root.share > 0
            radius: height / 2
            color: Tokens.textOverScrim
        }
    }

    FocusRing {
        visible: root.focused
        metrics: root.metrics
        targetRadius: root.radius
    }
}

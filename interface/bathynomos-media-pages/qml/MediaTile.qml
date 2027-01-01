import QtQuick
import QtQuick.Shapes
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

    readonly property bool covered: cover.toString() !== "" && art.status !== Image.Error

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

    Image {
        id: art

        visible: false
        source: root.cover
        sourceSize.height: Math.ceil(root.height * Screen.devicePixelRatio)
        asynchronous: true
        mipmap: true
    }

    // The corners cut the cover without a layer, which a row would pay for at each tile.
    Shape {
        anchors.fill: parent
        visible: art.status === Image.Ready
        preferredRendererType: Shape.CurveRenderer

        ShapePath {
            readonly property real fill: Math.max(root.width / Math.max(1, art.width), root.height / Math.max(1, art.height))
            // A fill is drawn by the pixels of the screen, and placed by those of the window.
            readonly property real level: fill * Screen.devicePixelRatio

            strokeWidth: -1
            fillItem: art
            fillTransform: PlanarTransform.fromAffineMatrix(level, 0, 0, level, (root.width - art.width * fill) / 2, (root.height - art.height * fill) / 2)

            PathRectangle {
                width: root.width
                height: root.height
                radius: root.radius
            }
        }
    }

    UiText {
        anchors.fill: parent
        anchors.margins: root.metrics.space3
        anchors.bottomMargin: root.share < 0 ? root.metrics.space3 : 2 * root.metrics.space3 + root.metrics.sliderTrack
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

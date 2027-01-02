import QtQuick
import BathynomOS.Design
import BathynomOS.Media

// What comes after the last page.
Item {
    id: root

    required property MediaSpace space
    required property Metrics metrics
    required property bool shown

    readonly property var view: space.book
    readonly property var next: view.next
    readonly property real coverHeight: metrics.mediaTileLarge

    opacity: shown ? 1 : 0
    visible: opacity > 0
    enabled: shown

    Behavior on opacity {
        NumberAnimation {
            duration: Motion.reduced ? 0 : Tokens.durationSlow
        }
    }

    Rectangle {
        anchors.fill: parent
        color: Qt.alpha(Tokens.bgBase, 0.94)
    }

    // Back to the last page.
    MultiPointTouchArea {
        anchors.fill: parent
        mouseEnabled: false
        onReleased: root.space.comeBack()
    }

    Column {
        anchors.centerIn: parent
        width: root.width - 2 * root.metrics.marginX
        spacing: root.metrics.space5

        UiText {
            width: parent.width
            metrics: root.metrics
            textStyle: UiText.Title
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            //: %1 is a book: "Volume 3".
            text: qsTr("End of “%1”").arg(Words.shortly(root.view.book))
        }

        CoverArt {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: root.next !== undefined
            height: root.coverHeight
            width: Math.round(0.71 * height)
            cover: root.next ? root.next.cover + Math.ceil(width * Screen.devicePixelRatio) : ""
            leftRadius: root.metrics.radiusMedium
            rightRadius: leftRadius
        }

        UiText {
            width: parent.width
            visible: root.next !== undefined
            metrics: root.metrics
            textStyle: UiText.Label
            horizontalAlignment: Text.AlignHCenter
            elide: Text.ElideRight
            text: Words.name(root.next)
        }

        Row {
            anchors.horizontalCenter: parent.horizontalCenter
            spacing: root.metrics.space4

            PillButton {
                visible: root.next !== undefined
                metrics: root.metrics
                focused: true
                text: qsTr("Read on")
                touched: onward.pressed

                Tap {
                    id: onward

                    metrics: root.metrics
                    gesturePolicy: TapHandler.ReleaseWithinBounds
                    onTapped: root.space.choose(0)
                }
            }

            PillButton {
                metrics: root.metrics
                focused: root.next === undefined
                text: qsTr("Close the book")
                touched: closing.pressed

                Tap {
                    id: closing

                    metrics: root.metrics
                    gesturePolicy: TapHandler.ReleaseWithinBounds
                    onTapped: root.space.choose(1)
                }
            }
        }
    }
}

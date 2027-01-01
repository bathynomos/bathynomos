import QtQuick
import BathynomOS.Design

// The picture of a film or of a series, at the right behind a page, lost in its ground
// where words and tiles are.
Item {
    id: root

    required property url picture

    clip: true

    Image {
        id: art

        anchors.right: parent.right
        width: Math.min(parent.width, height * 16 / 9)
        height: 0.78 * parent.height
        source: root.picture
        sourceSize.width: Math.ceil(width * Screen.devicePixelRatio)
        asynchronous: true
        retainWhileLoading: true
        fillMode: Image.PreserveAspectCrop
        opacity: root.picture.toString() !== "" && status !== Image.Error && implicitWidth > 0 ? 1 : 0

        Behavior on opacity {
            NumberAnimation {
                duration: Motion.reduced ? 0 : Tokens.durationSlow
            }
        }

        Rectangle {
            width: 0.6 * parent.width
            height: parent.height
            gradient: Gradient {
                orientation: Gradient.Horizontal

                GradientStop {
                    position: 0
                    color: Tokens.bgBase
                }
                GradientStop {
                    position: 1
                    color: Qt.alpha(Tokens.bgBase, 0)
                }
            }
        }

        Rectangle {
            anchors.bottom: parent.bottom
            width: parent.width
            height: 0.55 * parent.height
            gradient: Gradient {
                GradientStop {
                    position: 0
                    color: Qt.alpha(Tokens.bgBase, 0)
                }
                GradientStop {
                    position: 1
                    color: Tokens.bgBase
                }
            }
        }

        // Under the line of the time.
        Rectangle {
            width: parent.width
            height: 0.2 * parent.height
            gradient: Gradient {
                GradientStop {
                    position: 0
                    color: Qt.alpha(Tokens.bgBase, 0.75)
                }
                GradientStop {
                    position: 1
                    color: Qt.alpha(Tokens.bgBase, 0)
                }
            }
        }
    }
}

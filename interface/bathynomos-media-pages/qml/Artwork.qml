import QtQuick
import BathynomOS.Design

// The picture of a title, at the right behind a page or across its top, lost in its ground
// where words and tiles are.
Item {
    id: root

    required property url picture
    // It is a cover, whose top tells the most.
    property bool covers: false
    // It has the width of the page, which is upright.
    property bool across: false

    readonly property real shape: covers ? 1 : 16 / 9
    // How much of the page it takes, and how much of it is lost in the ground at its foot.
    readonly property real part: across ? 0.55 : 0.78
    readonly property real lost: across ? 0.75 : 0.55

    clip: true

    Image {
        id: art

        anchors.right: parent.right
        width: root.across ? parent.width : Math.min(parent.width, height * root.shape)
        height: root.part * parent.height
        source: root.picture
        sourceSize.width: Math.ceil(width * Screen.devicePixelRatio)
        asynchronous: true
        retainWhileLoading: true
        fillMode: Image.PreserveAspectCrop
        verticalAlignment: root.covers ? Image.AlignTop : Image.AlignVCenter
        opacity: root.picture.toString() !== "" && status !== Image.Error && implicitWidth > 0 ? 1 : 0

        Behavior on opacity {
            NumberAnimation {
                duration: Motion.reduced ? 0 : Tokens.durationSlow
            }
        }

        Rectangle {
            width: 0.6 * parent.width
            height: parent.height
            visible: !root.across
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
            height: root.lost * parent.height
            gradient: Gradient {
                GradientStop {
                    position: 0
                    color: Qt.alpha(Tokens.bgBase, 0)
                }
                // The words are over a picture that is across the page.
                GradientStop {
                    position: 0.6
                    color: Qt.alpha(Tokens.bgBase, root.across ? 0.8 : 0.6)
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

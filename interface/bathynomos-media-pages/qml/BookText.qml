pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Media

// How the text of novels looks, which changes beside this.
Item {
    id: root

    required property MediaSpace space
    required property Metrics metrics
    required property bool shown

    readonly property var view: space.book
    // Beside the pages, or else over their bottom.
    readonly property bool beside: view.beside === true
    // The width that the pages leave it, as the novel counts it.
    readonly property real room: width / 3

    opacity: shown ? 1 : 0
    visible: opacity > 0
    enabled: shown

    Behavior on opacity {
        NumberAnimation {
            duration: Motion.reduced ? 0 : root.shown ? Tokens.durationBase : Tokens.durationLeave
        }
    }

    component Setting: RowFrame {
        id: setting

        required property int place
        required property string label
        // Empty for one that shows otherwise.
        property string value
        // Whether its parts are what a finger touches.
        property bool parted: false
        default property alias shows: side.data

        width: parent.width
        metrics: root.metrics
        focused: root.view.settings === true && root.view.focus === place
        touched: finger.pressed

        Tap {
            id: finger

            enabled: !setting.parted
            metrics: root.metrics
            onTapped: root.space.changeText(setting.place, true)
        }

        UiText {
            x: setting.contentX
            anchors.verticalCenter: parent.verticalCenter
            width: side.x - x - root.metrics.space3
            metrics: root.metrics
            elide: Text.ElideRight
            text: setting.label
        }

        Row {
            id: side

            anchors.right: parent.right
            anchors.rightMargin: root.metrics.rowPadding
            anchors.verticalCenter: parent.verticalCenter
            spacing: root.metrics.space2

            Icon {
                anchors.verticalCenter: parent.verticalCenter
                visible: setting.value !== "" && setting.focused
                size: root.metrics.chevronSize
                name: "caret-left"
                color: Tokens.textPrimary
            }

            UiText {
                visible: setting.value !== ""
                metrics: root.metrics
                color: setting.focused ? Tokens.textPrimary : Tokens.textSecondary
                text: setting.value
            }

            Icon {
                anchors.verticalCenter: parent.verticalCenter
                visible: setting.value !== "" && setting.focused
                size: root.metrics.chevronSize
                name: "caret-right"
                color: Tokens.textPrimary
            }
        }
    }

    // Makes the text smaller, or larger.
    component Letter: UiText {
        id: letter

        required property bool larger

        anchors.verticalCenter: parent?.verticalCenter
        metrics: root.metrics
        textStyle: larger ? UiText.Title : UiText.Caption
        text: "A"

        Tap {
            metrics: root.metrics
            onTapped: root.space.changeText(0, letter.larger)
        }
    }

    Rectangle {
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        width: root.beside ? root.room : parent.width
        height: root.beside ? parent.height : column.height + column.y + root.metrics.viewHeight - root.metrics.contentBottom
        color: Tokens.bgOverlay

        // A finger there does not touch the pages.
        MultiPointTouchArea {
            anchors.fill: parent
            mouseEnabled: false
        }

        Column {
            id: column

            x: root.metrics.space4
            y: root.metrics.panelPaddingY
            width: parent.width - 2 * x

            UiText {
                leftPadding: root.metrics.rowPadding
                bottomPadding: root.metrics.space4
                metrics: root.metrics
                textStyle: UiText.Heading
                //: How the text of a novel looks.
                text: qsTr("Text")
            }

            Setting {
                place: 0
                //: Of the letters.
                label: qsTr("Size")
                parted: true

                Letter {
                    larger: false
                }

                Rectangle {
                    anchors.verticalCenter: parent?.verticalCenter
                    width: root.metrics.stepTrack
                    height: root.metrics.sliderTrack
                    radius: height / 2
                    color: Tokens.strokeStrong

                    Rectangle {
                        width: Math.max(height, (root.view.size ?? 0) * parent.width)
                        height: parent.height
                        radius: parent.radius
                        color: Tokens.accent
                    }
                }

                Letter {
                    larger: true
                }
            }

            Setting {
                place: 1
                label: qsTr("Margins")
                value: [
                    //: The margins of a page.
                    qsTr("Narrow"),
                    //: The margins of a page.
                    qsTr("Medium"),
                    //: The margins of a page.
                    qsTr("Wide")][root.view.margins] ?? ""
            }

            Setting {
                place: 2
                label: qsTr("Line spacing")
                value: [
                    //: The space between the lines.
                    qsTr("Tight"),
                    //: The space between the lines.
                    qsTr("Normal"),
                    //: The space between the lines.
                    qsTr("Loose")][root.view.spacing] ?? ""
            }

            Setting {
                place: 3
                //: The colours of the page of a novel.
                label: qsTr("Paper")
                value: [
                    //: The colours of a page.
                    qsTr("Dark"),
                    //: The colours of a page.
                    qsTr("Sepia"),
                    //: The colours of a page.
                    qsTr("Light")][root.view.paper] ?? ""
            }

            Setting {
                place: 4
                label: qsTr("Page number")

                Toggle {
                    metrics: root.metrics
                    on: root.view.isNumbered === true
                }
            }
        }
    }
}

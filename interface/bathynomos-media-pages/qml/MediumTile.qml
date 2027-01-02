pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design

// The way to the page of a medium: its name, over covers of what the player has of it.
Rectangle {
    id: root

    required property Metrics metrics
    required property string name
    required property string icon
    // Side by side across the tile; none leaves it plain.
    required property list<url> covers
    property bool focused: false

    // A finger touched it.
    signal chosen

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
    }

    Row {
        anchors.fill: parent

        Repeater {
            id: covers

            model: root.covers

            CoverArt {
                required property url modelData
                required property int index

                width: root.width / covers.count
                height: root.height
                cover: modelData
                leftRadius: index === 0 ? root.radius : 0
                rightRadius: index === covers.count - 1 ? root.radius : 0
            }
        }
    }

    // The name is read over any cover.
    Rectangle {
        anchors.fill: parent
        visible: covers.count > 0
        radius: root.radius
        gradient: Gradient {
            GradientStop {
                position: 0.2
                color: Qt.alpha(Tokens.screenBlack, 0)
            }
            GradientStop {
                position: 1
                color: Qt.alpha(Tokens.screenBlack, 0.85)
            }
        }
    }

    Row {
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.margins: root.metrics.space3
        spacing: root.metrics.space2

        Icon {
            id: glyph

            anchors.verticalCenter: parent.verticalCenter
            name: root.icon
            size: root.metrics.iconRow
            color: label.color
        }

        UiText {
            id: label

            width: parent.width - glyph.width - parent.spacing
            metrics: root.metrics
            textStyle: UiText.Label
            color: covers.count > 0 ? Tokens.textOverScrim : Tokens.textPrimary
            text: root.name
            elide: Text.ElideRight
        }
    }

    FocusRing {
        visible: root.focused
        metrics: root.metrics
        targetRadius: root.radius
    }
}

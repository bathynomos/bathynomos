pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design

// The tabs of a screen, between the glyphs of the buttons that change them.
// Tabs that do not all fit scroll between the glyphs, the active one in the
// middle.
Item {
    id: root

    required property int buttonLabels
    required property Metrics metrics
    required property list<string> labels
    // An icon for each tab, which then has its label only while it is active. On a
    // narrow screen the tabs are centred between the glyphs, at both ends.
    property list<string> icons
    // The position of the active tab.
    required property int current
    // Whether a finger opens a tab.
    property bool takesTouch: false

    signal tapped(int finger, int index)

    readonly property Item activeTab: tabs.count > 0 ? tabs.itemAt(current) : null
    readonly property real overflow: Math.max(0, row.width - viewport.width)
    // The room above and under the tabs that a finger takes.
    readonly property real touchRoom: Math.max(0, metrics.touchTarget - row.height) / 2
    readonly property real tabWidths: Array.from({
        length: tabs.count
    }, (_, i) => tabs.itemAt(i)?.width ?? 0).reduce((sum, width) => sum + width, 0)
    readonly property bool pictured: icons.length > 0
    readonly property bool spread: pictured && metrics.narrow
    // With icons, the width they take while the longest label shows.
    readonly property real widest: startRoom + endRoom + tabs.count * (metrics.iconRow + 2 * metrics.space3) + (tabs.count - 1) * metrics.space2 + 2 * (metrics.tabPaddingX - metrics.space3) + metrics.space3 + Math.max(0, ...labels.map(label => font.advanceWidth(label)))
    readonly property real endRoom: nextGlyphs.width + (spread ? metrics.space2 : metrics.space3)
    readonly property real startRoom: previousGlyphs.width + (spread ? metrics.space2 : metrics.space3)
    property real scroll: activeTab ? Math.max(0, Math.min(activeTab.x + (activeTab.width - viewport.width) / 2, overflow)) : 0

    implicitHeight: row.height

    FontMetrics {
        id: font

        font.family: Tokens.fontFamily
        font.weight: Tokens.fontWeight
        font.pixelSize: root.metrics.labelSize
    }

    Behavior on scroll {
        enabled: !Motion.reduced

        SpringAnimation {
            spring: Tokens.scrollSpring
            damping: Tokens.scrollDamping
        }
    }

    Ends {
        id: previousGlyphs

        place: Controller.L1Button
    }

    Item {
        id: viewport

        x: root.spread ? (parent.width - width) / 2 : root.startRoom
        width: Math.min(row.width, root.width - root.startRoom - (root.spread ? root.startRoom : root.endRoom))
        height: parent.height

        Flickable {
            anchors.fill: parent
            anchors.topMargin: -root.touchRoom
            anchors.bottomMargin: -root.touchRoom
            contentWidth: row.width
            contentX: root.scroll
            interactive: false
            clip: root.overflow > 0

            Row {
                id: row

                y: root.touchRoom
                // Between glyphs at both ends, tabs spread as far as they can.
                spacing: root.spread ? Math.max(0, Math.min(root.metrics.space3, (root.width - 2 * root.startRoom - root.tabWidths) / Math.max(1, tabs.count - 1))) : root.metrics.space2

                Repeater {
                    id: tabs

                    model: root.labels

                    delegate: Rectangle {
                        id: tab

                        required property int index
                        required property string modelData
                        readonly property bool active: index === root.current

                        width: content.width + 2 * (root.spread ? active ? root.metrics.space3 : root.metrics.space2 : root.pictured && !active ? root.metrics.space3 : root.metrics.tabPaddingX)
                        height: (root.pictured && !root.spread ? root.metrics.iconRow : label.implicitHeight) + 2 * root.metrics.tabPaddingY
                        radius: height / 2
                        color: active ? Tokens.bgControl : "transparent"

                        transform: Lift {
                            target: tab
                            focused: false
                            touched: tap.pressed
                        }

                        // Up to half the way to the next tab.
                        Item {
                            anchors.centerIn: parent
                            width: parent.width + row.spacing
                            height: root.metrics.touchTarget

                            Tap {
                                id: tap

                                metrics: root.metrics
                                enabled: root.takesTouch
                                onTapped: point => root.tapped(point.id, tab.index)
                            }
                        }

                        Row {
                            id: content

                            anchors.centerIn: parent
                            spacing: root.metrics.space3

                            Icon {
                                anchors.verticalCenter: parent.verticalCenter
                                visible: root.pictured
                                size: root.spread ? root.metrics.labelLine : root.metrics.iconRow
                                name: root.icons[tab.index] ?? ""
                                color: label.color
                            }

                            UiText {
                                id: label

                                visible: !root.pictured || tab.active
                                metrics: root.metrics
                                textStyle: UiText.Label
                                color: tab.active ? Tokens.textPrimary : Tokens.textSecondary
                                text: tab.modelData
                            }
                        }
                    }
                }
            }
        }

        Fade {
            width: root.metrics.space6
            opacity: Math.min(1, root.scroll / width)
        }

        Fade {
            anchors.right: parent.right
            width: root.metrics.space6
            rotation: 180
            opacity: Math.min(1, (root.overflow - root.scroll) / width)
        }
    }

    Ends {
        id: nextGlyphs

        x: root.spread ? parent.width - width : viewport.x + viewport.width + root.metrics.space3
        place: Controller.R1Button
    }

    // The button of an end, or the keys that stand for it.
    component Ends: Row {
        id: end

        required property int place

        anchors.verticalCenter: parent.verticalCenter
        spacing: root.metrics.space1

        Repeater {
            model: ControllerGlyphs.glyphs(end.place, root.buttonLabels)

            delegate: ButtonGlyph {
                required property string modelData

                name: modelData
                size: root.metrics.glyphSize
                color: Tokens.textPrimary
            }
        }
    }

    // From the background, at its left, to the tabs that scroll under it.
    component Fade: Rectangle {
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
}

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// The console's battery: a bolt while it charges, a body filled to its charge,
// then the percentage. Nothing on a console without one.
Row {
    id: root

    required property ShellController shell
    required property Metrics metrics
    // Over the picture of a theme, only `textPrimary` is sure to be read: how full
    // the body is and its notice tell a low battery.
    property bool overPicture: false
    readonly property color ink: {
        if (!overPicture && shell.batteryTone === Shell.WarningTone)
            return Tokens.warning;
        if (!overPicture && shell.batteryTone === Shell.DangerTone)
            return Tokens.danger;
        return Tokens.textPrimary;
    }
    readonly property color paleInk: Qt.alpha(ink, 0.28)

    visible: shell.batteryPercent >= 0
    spacing: metrics.space3

    Row {
        anchors.verticalCenter: parent.verticalCenter
        spacing: root.metrics.batteryTipWidth / 2

        Icon {
            visible: root.shell.batteryCharging
            anchors.verticalCenter: parent.verticalCenter
            size: root.metrics.batteryBolt
            name: "lightning"
            color: root.ink
        }

        Rectangle {
            id: body

            anchors.verticalCenter: parent.verticalCenter
            width: root.metrics.batteryWidth
            height: root.metrics.batteryHeight
            radius: root.metrics.batteryRadius
            color: root.paleInk

            Item {
                width: Math.max(root.metrics.batteryTipWidth, body.width * root.shell.batteryPercent / 100)
                height: body.height
                clip: true

                Rectangle {
                    width: body.width
                    height: body.height
                    radius: body.radius
                    color: root.ink
                }
            }
        }

        Rectangle {
            anchors.verticalCenter: parent.verticalCenter
            width: root.metrics.batteryTipWidth
            height: root.metrics.batteryTipHeight
            radius: width / 2
            color: root.shell.batteryPercent === 100 ? root.ink : root.paleInk
        }
    }

    UiText {
        anchors.verticalCenter: parent.verticalCenter
        metrics: root.metrics
        font.pixelSize: root.metrics.clockSize
        color: Tokens.textPrimary
        //: The charge of the battery: %1 is a percentage.
        text: qsTr("%1 %").arg(root.shell.batteryPercent)
    }
}

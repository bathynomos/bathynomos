import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// A notice: one sentence after the icon of its subject, the dot of a player or the
// picture of an achievement.
Rectangle {
    id: root

    required property Metrics metrics
    // A Phosphor name.
    property string icon: ""
    // A Shell.Tone.
    property int tone: Shell.InfoTone
    // The player whose dot takes the place of the icon; 0 for none.
    property int player: 0
    // The file of the picture that takes the place of the icon; null without one.
    property var picture: null
    property alias text: sentence.text

    implicitWidth: sentence.implicitWidth + subject.width + row.spacing + 2 * metrics.space4
    implicitHeight: Math.max(metrics.noticeHeight, sentence.height + 2 * metrics.space3)
    radius: metrics.radiusMedium
    color: Tokens.bgElevated
    border.color: Qt.tint(color, Tokens.edge)
    border.width: metrics.lineWidth

    Row {
        id: row

        anchors.verticalCenter: parent.verticalCenter
        x: root.metrics.space4
        spacing: root.metrics.space3

        Item {
            id: subject

            anchors.verticalCenter: parent.verticalCenter
            width: root.metrics.iconSize
            height: width

            ToneIcon {
                visible: !dot.visible && !picture.visible
                size: root.metrics.iconSize
                name: root.icon
                tone: root.tone
            }

            PlayerDot {
                id: dot

                visible: root.player > 0
                anchors.centerIn: parent
                metrics: root.metrics
                player: root.player
            }

            AchievementPicture {
                id: picture

                anchors.fill: parent
                visible: root.picture !== null
                metrics: root.metrics
                picture: root.picture ?? ""
                locked: false
            }
        }

        UiText {
            id: sentence

            anchors.verticalCenter: parent.verticalCenter
            width: root.width - subject.width - row.spacing - 2 * root.metrics.space4
            metrics: root.metrics
            textStyle: UiText.Label
            wrapMode: Text.Wrap
        }
    }
}

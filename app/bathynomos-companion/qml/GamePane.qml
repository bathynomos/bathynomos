import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import BathynomOS.Companion

// The chosen game, and what can be changed of it.
Rectangle {
    id: root

    // A row of the list, with what it tells of its game.
    required property var game

    signal titleAsked
    signal coverAsked
    signal patchAsked
    signal patchRemoved

    color: Look.palette.base

    ColumnLayout {
        anchors {
            left: parent.left
            right: parent.right
            top: parent.top
            margins: Tokens.space5
        }
        spacing: Tokens.space2

        CoverPicture {
            Layout.alignment: Qt.AlignHCenter
            Layout.preferredWidth: Tokens.cover
            Layout.preferredHeight: Tokens.cover
            cover: root.game?.cover ?? ""
        }
        Label {
            Layout.fillWidth: true
            Layout.topMargin: Tokens.space2
            text: root.game?.title ?? ""
            textFormat: Text.PlainText
            font.pointSize: Application.font.pointSize * Tokens.heading
            font.weight: Tokens.strong
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            maximumLineCount: 3
            elide: Text.ElideRight
        }
        Label {
            Layout.fillWidth: true
            Layout.bottomMargin: Tokens.space3
            text: root.game ? Words.about(root.game.system, root.game.size) : ""
            opacity: Tokens.quiet
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
        }
        ActionButton {
            Layout.fillWidth: true
            text: Words.changeTitle
            glyph: "title"
            onClicked: root.titleAsked()
        }
        ActionButton {
            Layout.fillWidth: true
            text: Words.chooseCover
            glyph: "picture"
            onClicked: root.coverAsked()
        }
        ActionButton {
            Layout.fillWidth: true
            visible: !root.game?.patch
            text: Words.addTranslation
            glyph: "patch"
            onClicked: root.patchAsked()
        }
        ActionButton {
            Layout.fillWidth: true
            visible: !!root.game?.patch
            text: Words.removeTranslation
            glyph: "remove"
            onClicked: root.patchRemoved()
        }
        Label {
            Layout.fillWidth: true
            text: root.game?.patch ?? ""
            textFormat: Text.PlainText
            opacity: Tokens.quiet
            horizontalAlignment: Text.AlignHCenter
            elide: Text.ElideMiddle
        }
    }
}

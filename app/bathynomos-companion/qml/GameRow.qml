import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import BathynomOS.Companion

// A game in a list: what it is, and the room that it takes.
RowLayout {
    id: root

    required property string title
    required property string system
    required property real size
    required property url cover
    // The updates and add-ons that go with it.
    required property var beside
    required property int kind
    required property string version

    readonly property string detail: kind === Preparation.Game ? Words.beside(beside) : Words.withoutGame(kind, version)

    spacing: Tokens.space3

    CoverPicture {
        Layout.preferredWidth: Tokens.thumbnail
        Layout.preferredHeight: Tokens.thumbnail
        cover: root.cover
    }
    ColumnLayout {
        Layout.fillWidth: true
        spacing: 0

        Label {
            Layout.fillWidth: true
            text: root.title
            textFormat: Text.PlainText
            elide: Text.ElideRight
        }
        Label {
            Layout.fillWidth: true
            visible: root.detail !== ""
            text: root.detail
            opacity: Tokens.quiet
            font.pointSize: Application.font.pointSize * Tokens.detail
            elide: Text.ElideRight
        }
    }
    Label {
        text: Words.system(root.system)
        textFormat: Text.PlainText
        opacity: Tokens.quiet
    }
    Label {
        Layout.preferredWidth: Tokens.sizeColumn
        text: Words.size(root.size)
        opacity: Tokens.quiet
        horizontalAlignment: Text.AlignRight
    }
}

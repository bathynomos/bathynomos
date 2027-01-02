import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import BathynomOS.Companion

// Asks before something is removed.
Dialog {
    id: root

    required property string heading
    required property string text
    required property string glyph

    anchors.centerIn: Overlay.overlay
    modal: true
    width: Math.min(Tokens.column, Overlay.overlay?.width ?? 0)

    // The styles would take the name for formatted text in a title.
    ColumnLayout {
        width: parent.width
        spacing: Tokens.space3

        Label {
            Layout.fillWidth: true
            text: root.heading
            textFormat: Text.PlainText
            font.weight: Tokens.strong
            wrapMode: Text.Wrap
        }
        Label {
            Layout.fillWidth: true
            text: root.text
            wrapMode: Text.Wrap
        }
    }
    footer: DialogButtonBox {
        ActionButton {
            text: Words.cancel
            DialogButtonBox.buttonRole: DialogButtonBox.RejectRole
        }
        ActionButton {
            text: Words.remove
            glyph: root.glyph
            DialogButtonBox.buttonRole: DialogButtonBox.AcceptRole
        }
    }
}

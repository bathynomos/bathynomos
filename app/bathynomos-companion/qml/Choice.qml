import QtQuick
import QtQuick.Controls

// A choice among texts that others wrote, shown as they are.
ComboBox {
    id: root

    delegate: ItemDelegate {
        id: entry

        required property string modelData
        required property int index

        width: ListView.view.width
        highlighted: root.highlightedIndex === index
        Accessible.name: modelData

        contentItem: Label {
            text: entry.modelData
            textFormat: Text.PlainText
            elide: Text.ElideRight
            verticalAlignment: Text.AlignVCenter
        }
    }
}

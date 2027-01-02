import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import BathynomOS.Companion

// The only window.
ApplicationWindow {
    id: root

    required property string style
    // What to look for games in from the start.
    required property var places

    width: Tokens.windowWidth
    height: Tokens.windowHeight
    minimumWidth: Tokens.smallestWidth
    minimumHeight: Tokens.smallestHeight
    visible: true
    //: The name of the system, which its app for a computer has too.
    title: qsTr("BathynomOS")

    Binding {
        target: Look
        property: "style"
        value: root.style
    }
    Binding {
        target: Look
        property: "palette"
        value: root.palette
    }
    RowLayout {
        anchors.fill: parent
        spacing: 0

        Rectangle {
            Layout.fillHeight: true
            Layout.preferredWidth: Tokens.sidebar
            color: Qt.alpha(Look.palette.windowText, Tokens.sunken)

            ColumnLayout {
                anchors {
                    fill: parent
                    margins: Tokens.space2
                }
                spacing: Tokens.space1

                ItemDelegate {
                    Layout.fillWidth: true
                    text: Words.prepareGames
                    icon.source: Look.icon("prepare")
                    icon.width: Tokens.glyph
                    icon.height: Tokens.glyph
                    spacing: Tokens.space3
                    highlighted: true
                }
                Item {
                    Layout.fillHeight: true
                }
            }
        }
        PreparePage {
            places: root.places
            Layout.fillWidth: true
            Layout.fillHeight: true
        }
    }
}

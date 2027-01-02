pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls
import QtQuick.Dialogs
import QtQuick.Layouts
import BathynomOS.Companion

// The settings of the app, and the extensions that the player added.
ScrollView {
    id: root

    // Nothing changes under the games that are prepared.
    required property bool locked

    readonly property bool open: Options.access === Options.Open

    contentWidth: availableWidth
    // The files that extensions were given may have moved meanwhile.
    onVisibleChanged: {
        if (visible)
            Options.refreshPlugins();
    }

    ColumnLayout {
        width: root.availableWidth
        spacing: Tokens.space3

        Label {
            Layout.margins: Tokens.space5
            Layout.bottomMargin: 0
            text: Words.settings
            font.pointSize: Application.font.pointSize * Tokens.title
            font.weight: Tokens.strong
        }
        Label {
            Layout.fillWidth: true
            Layout.leftMargin: Tokens.space5
            Layout.rightMargin: Tokens.space5
            visible: !root.open
            text: Options.access === Options.Elsewhere ? Words.otherWindow : Words.notOpened
            wrapMode: Text.Wrap
        }
        Heading {
            text: Words.covers
        }
        Card {
            Layout.fillWidth: true
            Layout.leftMargin: Tokens.space5
            Layout.rightMargin: Tokens.space5
            implicitHeight: coverRows.implicitHeight
            enabled: root.open

            ColumnLayout {
                id: coverRows

                width: parent.width
                spacing: 0

                SettingRow {
                    Layout.fillWidth: true
                    glyph: "picture"
                    title: Words.coverSite
                    text: Words.coverSiteText

                    Switch {
                        checked: Options.covers
                        Accessible.name: Words.coverSite
                        onToggled: Options.covers = checked
                    }
                }
                SettingRow {
                    Layout.fillWidth: true
                    visible: Options.covers
                    glyph: "key"
                    title: Words.coverKey
                    text: Words.coverKeyText

                    TextField {
                        text: Options.coverKey
                        echoMode: TextInput.Password
                        inputMethodHints: Qt.ImhSensitiveData | Qt.ImhNoPredictiveText
                        Accessible.name: Words.coverKey
                        onEditingFinished: Options.coverKey = text
                    }
                    ActionButton {
                        text: Words.getKey
                        glyph: "site"
                        onClicked: Qt.openUrlExternally(Options.keyPage)
                    }
                }
            }
        }
        Heading {
            text: Words.developer
        }
        Card {
            Layout.fillWidth: true
            Layout.leftMargin: Tokens.space5
            Layout.rightMargin: Tokens.space5
            implicitHeight: developer.implicitHeight
            enabled: root.open && !root.locked

            ColumnLayout {
                id: developer

                width: parent.width
                spacing: 0

                SettingRow {
                    Layout.fillWidth: true
                    glyph: "developer"
                    title: Words.developerMode
                    text: Words.developerText

                    Switch {
                        checked: Options.developer
                        Accessible.name: Words.developerMode
                        onToggled: Options.developer = checked
                    }
                }
                SettingRow {
                    Layout.fillWidth: true
                    visible: Options.developer
                    glyph: "files"
                    title: Words.addExtension
                    text: Words.addExtensionText

                    ActionButton {
                        text: Options.adding ? Words.adding : Words.choose
                        glyph: "folder"
                        enabled: !Options.adding
                        onClicked: archive.open()
                    }
                }
                SettingRow {
                    Layout.fillWidth: true
                    visible: Options.developer && title
                    glyph: "warning"
                    title: Words.refusal(Options.refusal, Options.detail)
                }
            }
        }
        Heading {
            visible: plugins.count > 0
            text: Words.extensions
        }
        Repeater {
            id: plugins

            model: Options.developer ? Options : null
            delegate: PluginCard {
                enabled: !root.locked
                Layout.fillWidth: true
                Layout.leftMargin: Tokens.space5
                Layout.rightMargin: Tokens.space5
            }
        }
        Item {
            implicitHeight: Tokens.space5
        }
    }
    FileDialog {
        id: archive

        title: Words.addExtension
        nameFilters: [Words.extensions + " (*.bathynomos-plugin)"]
        onAccepted: Options.addPlugin(selectedFile)
    }

    component Heading: Label {
        Layout.leftMargin: Tokens.space5
        Layout.topMargin: Tokens.space3
        font.weight: Tokens.strong
    }
}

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
    Component.onCompleted: Repositories.updateAll()

    Connections {
        target: Options

        function onPluginsChanged(): void {
            Repositories.refresh();
        }
    }
    Connections {
        target: Repositories

        function onPluginsChanged(): void {
            Options.refreshPlugins();
            Repositories.refresh();
        }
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
                    glyph: "addRepository"
                    title: Words.addRepository
                    text: Words.addRepositoryText

                    ActionButton {
                        text: Words.add
                        glyph: "addRepository"
                        onClicked: newRepository.show("")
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
            visible: Options.developer && (repositories.count > 0 || plugins.count > 0)
            text: Words.extensions
        }
        Repeater {
            id: repositories

            // A number, so that the rows stay when what they show changes.
            model: Options.developer ? Repositories.list.length : 0
            delegate: RepositoryCard {
                required property int index

                repository: Repositories.list[index]
                enabled: !root.locked
                Layout.fillWidth: true
                Layout.leftMargin: Tokens.space5
                Layout.rightMargin: Tokens.space5
                onKeyAsked: newRepository.show(repository.address)
            }
        }
        // Those that come from a file.
        Repeater {
            id: plugins

            model: Options.developer ? Options : null
            delegate: Card {
                id: alone

                required property var plugin

                enabled: !root.locked
                visible: !plugin.repository
                Layout.fillWidth: true
                Layout.leftMargin: Tokens.space5
                Layout.rightMargin: Tokens.space5
                implicitHeight: rows.implicitHeight

                PluginRows {
                    id: rows

                    width: parent.width
                    plugin: alone.plugin
                }
            }
        }
        Item {
            implicitHeight: Tokens.space5
        }
    }
    RepositoryDialog {
        id: newRepository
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

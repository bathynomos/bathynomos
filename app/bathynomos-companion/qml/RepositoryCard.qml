pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import BathynomOS.Companion

// A repository, the extensions that the player has from it, and those that it offers.
Card {
    id: root

    required property var repository

    readonly property string told: {
        if (repository.busy)
            return Words.checking;
        if (repository.failure !== Repositories.None)
            return Words.failure(repository.failure);
        return repository.checked ? Words.checked(repository.checked, repository.offers.some(offer => offer.update)) : "";
    }

    signal keyAsked

    implicitHeight: rows.implicitHeight

    ColumnLayout {
        id: rows

        width: parent.width
        spacing: 0

        SettingRow {
            Layout.fillWidth: true
            glyph: "repository"
            title: root.repository.name
            text: [root.repository.address, root.repository.private ? Words.isPrivate : "", root.told].filter(part => part).join(" · ")

            ActionButton {
                visible: root.repository.asksForKey
                enabled: !root.repository.busy
                text: Words.changeKey
                glyph: "key"
                onClicked: root.keyAsked()
            }
            ActionButton {
                text: Words.check
                glyph: "refresh"
                enabled: !root.repository.busy
                onClicked: Repositories.check(root.repository.address)
            }
            ActionButton {
                text: Words.remove
                glyph: "forget"
                enabled: !root.repository.busy
                onClicked: removal.open()
            }
        }
        SettingRow {
            Layout.fillWidth: true
            title: Words.updateByItself
            text: Words.updateByItselfText

            Switch {
                checked: root.repository.automatic
                Accessible.name: Words.updateByItself
                onToggled: {
                    Repositories.updateByItself(root.repository.address, checked);
                    checked = Qt.binding(() => root.repository.automatic);
                }
            }
        }
        Repeater {
            model: Options
            delegate: PluginRows {
                Layout.fillWidth: true
                visible: plugin.repository === root.repository.address
                // It may be being replaced.
                enabled: !root.repository.busy
            }
        }
        Repeater {
            model: root.repository.offers.length
            delegate: SettingRow {
                id: offer

                required property int index

                readonly property var plugin: root.repository.offers[index]

                Layout.fillWidth: true
                glyph: "plugin"
                title: plugin.name
                text: plugin.runs ? Words.version(plugin.version) : Words.problem(Preparation.NotForThisComputer, plugin.name)

                ActionButton {
                    visible: offer.plugin.runs
                    enabled: !root.repository.busy
                    text: offer.plugin.update ? Words.update : Words.install
                    glyph: offer.plugin.update ? "update" : "install"
                    onClicked: Repositories.install(root.repository.address, offer.plugin.id)
                }
            }
        }
    }
    RemovalDialog {
        id: removal

        heading: Words.removeExtension(root.repository.name)
        text: Words.forgetText
        glyph: "forget"
        onAccepted: Repositories.forget(root.repository.address)
    }
}

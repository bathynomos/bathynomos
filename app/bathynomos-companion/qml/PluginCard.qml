pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls
import QtQuick.Dialogs
import QtQuick.Layouts
import BathynomOS.Companion

// An extension, its options and the files that it asks for.
Card {
    id: root

    required property var plugin

    implicitHeight: rows.implicitHeight

    ColumnLayout {
        id: rows

        width: parent.width
        spacing: 0

        SettingRow {
            Layout.fillWidth: true
            glyph: "plugin"
            title: root.plugin.name
            text: root.plugin.runs ? Words.version(root.plugin.version) : Words.problem(Preparation.NotForThisComputer, root.plugin.name)

            Switch {
                checked: root.plugin.used
                enabled: root.plugin.runs
                Accessible.name: Words.useExtension
                onToggled: {
                    Options.usePlugin(root.plugin.id, checked);
                    checked = Qt.binding(() => root.plugin.used);
                }
            }
            ActionButton {
                text: Words.remove
                glyph: "remove"
                onClicked: removal.open()
            }
        }
        Repeater {
            // A number, so that the rows stay when what they show changes.
            model: root.plugin.files.length
            delegate: SettingRow {
                id: file

                required property int index

                readonly property var asked: root.plugin.files[index]

                Layout.fillWidth: true
                title: asked.label
                text: asked.file || (asked.required ? Words.needed : Words.optional)

                ActionButton {
                    text: Words.choose
                    glyph: "folder"
                    onClicked: {
                        given.asked = file.asked.id;
                        given.open();
                    }
                }
                ActionButton {
                    visible: file.asked.file
                    text: Words.remove
                    glyph: "clear"
                    onClicked: Options.giveFile(root.plugin.id, file.asked.id, "")
                }
            }
        }
        Repeater {
            model: root.plugin.options.length
            delegate: SettingRow {
                id: option

                required property int index

                readonly property var shown: root.plugin.options[index]
                readonly property var value: shown.value

                function choose(value: var): void {
                    Options.chooseOption(root.plugin.id, shown.id, value);
                }

                Layout.fillWidth: true
                title: shown.label

                Loader {
                    sourceComponent: typeof option.value === "boolean" ? onOrOff : option.shown.choices.length > 0 ? choice : field
                }
                Component {
                    id: onOrOff

                    Switch {
                        checked: option.value
                        Accessible.name: option.title
                        onToggled: {
                            option.choose(checked);
                            checked = Qt.binding(() => option.value);
                        }
                    }
                }
                Component {
                    id: choice

                    Choice {
                        function follow(): void {
                            currentIndex = Qt.binding(() => option.shown.choices.indexOf(option.value));
                        }

                        model: option.shown.labels
                        Accessible.name: option.title
                        Component.onCompleted: follow()
                        onActivated: index => {
                            option.choose(option.shown.choices[index]);
                            follow();
                        }
                    }
                }
                Component {
                    id: field

                    TextField {
                        readonly property bool numeric: typeof option.value === "number"

                        function follow(): void {
                            text = Qt.binding(() => numeric ? Number(option.value).toLocaleString(Qt.locale(), "f", -128) : option.value);
                        }

                        validator: numeric ? number : null
                        Accessible.name: option.title
                        Component.onCompleted: follow()
                        onEditingFinished: {
                            option.choose(numeric ? Number.fromLocaleString(Qt.locale(), text) : text);
                            // What the extension does not take is as it was.
                            follow();
                        }

                        DoubleValidator {
                            id: number
                        }
                    }
                }
            }
        }
    }
    FileDialog {
        id: given

        property string asked

        title: Words.chooseFiles
        onAccepted: Options.giveFile(root.plugin.id, asked, selectedFile)
    }
    Dialog {
        id: removal

        anchors.centerIn: Overlay.overlay
        modal: true
        width: Math.min(Tokens.column, Overlay.overlay?.width ?? 0)
        onAccepted: Options.removePlugin(root.plugin.id)

        // The styles would take the name for formatted text in a title.
        ColumnLayout {
            width: parent.width
            spacing: Tokens.space3

            Label {
                Layout.fillWidth: true
                text: Words.removeExtension(root.plugin.name)
                textFormat: Text.PlainText
                font.weight: Tokens.strong
                wrapMode: Text.Wrap
            }
            Label {
                Layout.fillWidth: true
                text: Words.removeText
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
                glyph: "remove"
                DialogButtonBox.buttonRole: DialogButtonBox.AcceptRole
            }
        }
    }
}

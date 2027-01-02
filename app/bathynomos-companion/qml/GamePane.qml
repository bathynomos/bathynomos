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
    signal filesAsked
    signal wayChosen(way: int)
    signal takenAway(beside: int)

    // Whether plugins make this game.
    readonly property bool raw: (game?.ways.length ?? 0) > 0
    // An update or an add-on stays as its maker named it.
    readonly property bool isGame: game?.kind === Preparation.Game

    color: Look.palette.base

    Flickable {
        anchors.fill: parent
        clip: true
        contentHeight: rows.height + 2 * Tokens.space5
        boundsBehavior: Flickable.StopAtBounds

        ScrollBar.vertical: ScrollBar {}

        ColumnLayout {
            id: rows

            x: Tokens.space5
            y: Tokens.space5
            width: parent.width - 2 * Tokens.space5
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
                text: !root.game ? "" : root.raw && !root.game.system ? Words.ofFiles(root.game.files, root.game.size) : Words.about(root.game.system, root.game.size)
                opacity: Tokens.quiet
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
            }
            ActionButton {
                Layout.fillWidth: true
                visible: root.isGame
                text: Words.changeTitle
                glyph: "title"
                onClicked: root.titleAsked()
            }
            ActionButton {
                Layout.fillWidth: true
                visible: root.isGame
                text: Words.chooseCover
                glyph: "picture"
                onClicked: root.coverAsked()
            }
            ActionButton {
                Layout.fillWidth: true
                visible: root.isGame && !root.raw && !root.game?.patch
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
            ActionButton {
                Layout.fillWidth: true
                visible: root.game?.several ?? false
                text: Words.addFiles
                glyph: "files"
                onClicked: root.filesAsked()
            }
            Label {
                Layout.topMargin: Tokens.space3
                visible: beside.count > 0
                text: Words.withGame
                opacity: Tokens.quiet
            }
            Repeater {
                id: beside

                model: root.game?.beside ?? []
                delegate: RowLayout {
                    id: part

                    required property int index
                    required property var modelData

                    readonly property bool isUpdate: modelData.kind === Preparation.Update
                    readonly property string name: isUpdate ? Words.updateTo(modelData.version) : Words.addOn

                    Layout.fillWidth: true
                    spacing: Tokens.space2

                    Glyph {
                        glyph: part.isUpdate ? "update" : "addOn"
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 0

                        Label {
                            Layout.fillWidth: true
                            text: part.name
                            elide: Text.ElideRight
                        }
                        Label {
                            text: Words.size(part.modelData.size)
                            opacity: Tokens.quiet
                            font.pointSize: Application.font.pointSize * Tokens.detail
                        }
                    }
                    ToolButton {
                        icon.source: Look.icon("clear")
                        icon.width: Tokens.glyph
                        icon.height: Tokens.glyph
                        Accessible.name: Words.removal(part.name)
                        ToolTip.text: Words.remove
                        ToolTip.visible: hovered
                        ToolTip.delay: Application.styleHints.mousePressAndHoldInterval
                        onClicked: root.takenAway(part.index)
                    }
                }
            }
            Label {
                Layout.topMargin: Tokens.space3
                visible: root.raw
                text: Words.madeWith
                opacity: Tokens.quiet
            }
            Label {
                Layout.fillWidth: true
                visible: root.raw && root.game.ways.length === 1
                text: root.raw ? root.game.ways[0] : ""
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
            }
            Choice {
                id: ways

                function follow(): void {
                    currentIndex = Qt.binding(() => root.game?.way ?? -1);
                }

                Layout.fillWidth: true
                visible: root.raw && root.game.ways.length > 1
                model: root.game?.ways ?? []
                Accessible.name: Words.madeWith
                Component.onCompleted: follow()
                onModelChanged: follow()
                onActivated: index => {
                    root.wayChosen(index);
                    follow();
                }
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
}

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import BathynomOS.Companion

// The covers that SteamGridDB has of a game, for the player to choose one.
Page {
    id: root

    // The game that the cover is for.
    property int row: -1

    signal chosen(row: int, picture: url)
    signal pictureAsked
    signal closed

    function show(row: int, title: string): void {
        root.row = row;
        heading.text = title;
        // File names tell regions and versions after the title, which the site does not know.
        field.text = title.replace(/\s*[(\[].*$/, "") || title;
        visible = true;
        field.forceActiveFocus();
        covers.lookFor(field.text);
    }

    function close(): void {
        visible = false;
        covers.forget();
        closed();
    }

    visible: false

    Shortcut {
        sequences: [StandardKey.Cancel]
        enabled: root.visible
        onActivated: root.close()
    }
    Covers {
        id: covers

        // What was chosen was for the covers before.
        onModelReset: grid.currentIndex = -1
        onTaken: picture => {
            root.chosen(root.row, picture);
            root.close();
        }
    }
    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        ColumnLayout {
            Layout.margins: Tokens.space5
            Layout.bottomMargin: 0
            spacing: Tokens.space3

            RowLayout {
                spacing: Tokens.space2

                ActionButton {
                    flat: true
                    glyph: "back"
                    Accessible.name: Words.back
                    onClicked: root.close()
                }
                Label {
                    id: heading

                    Layout.fillWidth: true
                    textFormat: Text.PlainText
                    font.pointSize: Application.font.pointSize * Tokens.title
                    font.weight: Tokens.strong
                    elide: Text.ElideRight
                }
                ActionButton {
                    text: Words.ownPicture
                    glyph: "folder"
                    onClicked: root.pictureAsked()
                }
            }
            RowLayout {
                spacing: Tokens.space2

                TextField {
                    id: field

                    Layout.fillWidth: true
                    Layout.minimumWidth: Tokens.cover
                    Layout.maximumWidth: Tokens.destination
                    Layout.preferredWidth: Tokens.destination
                    Accessible.name: Words.title
                    onAccepted: covers.lookFor(text)
                }
                ActionButton {
                    text: Words.search
                    glyph: "search"
                    onClicked: covers.lookFor(field.text)
                }
                Choice {
                    id: games

                    function follow(): void {
                        currentIndex = Qt.binding(() => covers.game);
                    }

                    Layout.fillWidth: true
                    Layout.minimumWidth: Tokens.cover
                    Layout.maximumWidth: Tokens.destination
                    Layout.preferredWidth: Tokens.destination
                    visible: count > 1
                    model: covers.games
                    Accessible.name: Words.game
                    Component.onCompleted: follow()
                    onModelChanged: follow()
                    onActivated: index => {
                        covers.chooseGame(index);
                        follow();
                    }
                }
                Label {
                    Layout.fillWidth: true
                    Layout.minimumWidth: implicitWidth
                    text: covers.count > 0 ? Words.pictures(covers.count) : ""
                    opacity: Tokens.quiet
                    horizontalAlignment: Text.AlignRight
                }
            }
        }
        Item {
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.leftMargin: Tokens.space5
            Layout.topMargin: Tokens.space3

            GridView {
                id: grid

                readonly property int columns: Math.max(1, Math.floor(width / Tokens.cover))

                anchors.fill: parent
                clip: true
                activeFocusOnTab: true
                keyNavigationEnabled: true
                currentIndex: -1
                onActiveFocusChanged: {
                    if (activeFocus && currentIndex < 0 && count > 0)
                        currentIndex = 0;
                }
                boundsBehavior: Flickable.StopAtBounds
                cellWidth: Math.floor(width / columns)
                cellHeight: cellWidth + Tokens.space5
                model: covers
                Keys.onReturnPressed: covers.take(currentIndex)
                Keys.onEnterPressed: covers.take(currentIndex)

                ScrollBar.vertical: ScrollBar {}
                delegate: Item {
                    id: cover

                    required property int index
                    required property url preview
                    required property string author

                    width: GridView.view.cellWidth
                    height: GridView.view.cellHeight

                    Rectangle {
                        anchors {
                            fill: parent
                            rightMargin: Tokens.space2
                            bottomMargin: Tokens.space2
                        }
                        radius: Tokens.radius
                        color: cover.GridView.isCurrentItem ? Qt.alpha(Look.palette.accent, Tokens.outline) : "transparent"
                        border.width: !cover.GridView.isCurrentItem ? 0 : grid.activeFocus ? Tokens.ring : Tokens.line
                        border.color: Look.palette.accent

                        ColumnLayout {
                            anchors {
                                fill: parent
                                margins: Tokens.space2
                            }
                            spacing: Tokens.space1

                            CoverPicture {
                                Layout.fillWidth: true
                                Layout.fillHeight: true
                                cover: cover.preview
                            }
                            Label {
                                Layout.fillWidth: true
                                text: cover.author ? Words.by(cover.author) : ""
                                textFormat: Text.PlainText
                                opacity: Tokens.quiet
                                elide: Text.ElideRight
                            }
                        }
                    }
                    MouseArea {
                        anchors.fill: parent
                        Accessible.role: Accessible.Button
                        Accessible.name: cover.author ? Words.by(cover.author) : Words.chooseCover
                        Accessible.onPressAction: grid.currentIndex = cover.index
                        onClicked: {
                            grid.currentIndex = cover.index;
                            grid.forceActiveFocus();
                        }
                        onDoubleClicked: covers.take(cover.index)
                    }
                }
            }
            BusyIndicator {
                anchors.centerIn: parent
                visible: covers.looking || covers.taking
            }
            Label {
                anchors.centerIn: parent
                width: Math.min(parent.width - 2 * Tokens.space5, Tokens.column)
                visible: covers.count === 0
                text: Words.obstacle(covers.obstacle)
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
            }
        }
        Rectangle {
            Layout.fillWidth: true
            Layout.preferredHeight: Tokens.bar
            color: Qt.alpha(Look.palette.windowText, Tokens.sunken)

            RowLayout {
                anchors {
                    fill: parent
                    leftMargin: Tokens.space5
                    rightMargin: Tokens.space5
                }
                spacing: Tokens.space2

                Label {
                    Layout.fillWidth: true
                    text: covers.count > 0 ? Words.obstacle(covers.obstacle) : ""
                    elide: Text.ElideRight
                }
                ActionButton {
                    text: Words.cancel
                    onClicked: root.close()
                }
                ActionButton {
                    text: Words.useCover
                    glyph: "picture"
                    highlighted: true
                    enabled: grid.currentItem !== null && !covers.taking
                    onClicked: covers.take(grid.currentIndex)
                }
            }
        }
    }
}

import QtQuick
import Hearth.Design
import Hearth.Shell

// What the app behind plays: its cover, its title and its artist, and what
// pauses or plays it. Left and right change the song.
RowFrame {
    id: root

    required property ShellController shell
    // An app that does not name what it plays goes by its own title and cover.
    readonly property string appTitle: shell.musicApp >= 0 ? shell.titleName(shell.musicApp) : ""
    readonly property string caption: [shell.musicPlaying ? "" : Strings.paused, shell.musicArtist].filter(part => part !== "").join(" · ")

    leadingWidth: metrics.rowArt
    textHeight: metrics.bodyLine + (artist.visible ? metrics.captionLine : 0)

    GameTile {
        anchors.left: parent.left
        anchors.leftMargin: root.metrics.rowPadding
        anchors.verticalCenter: parent.verticalCenter
        width: root.metrics.rowArt
        height: root.metrics.rowArt
        radius: root.metrics.radiusSmall
        metrics: root.metrics
        name: title.text
        cover: root.shell.musicCover !== "" ? root.shell.musicCover : root.shell.musicApp >= 0 ? root.shell.titleCover(root.shell.musicApp) : ""
        coverSize: width
        showsTitle: false
    }

    Column {
        anchors.left: parent.left
        anchors.right: songs.left
        anchors.verticalCenter: parent.verticalCenter
        anchors.leftMargin: root.contentX
        anchors.rightMargin: root.metrics.space3

        UiText {
            id: title

            width: parent.width
            height: root.metrics.bodyLine
            metrics: root.metrics
            elide: Text.ElideRight
            color: root.tint
            text: root.shell.musicTitle !== "" ? root.shell.musicTitle : root.appTitle
        }

        UiText {
            id: artist

            visible: text !== ""
            width: parent.width
            height: root.metrics.captionLine
            metrics: root.metrics
            textStyle: UiText.Caption
            elide: Text.ElideRight
            color: root.held ? root.tint : Tokens.textSecondary
            text: root.caption
        }
    }

    // As the chevrons of a value that left and right change.
    Row {
        id: songs

        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        anchors.rightMargin: root.metrics.rowPadding - root.metrics.chevronOffset
        spacing: root.metrics.space2
        opacity: root.focused && !root.held ? 1 : 0

        Icon {
            anchors.verticalCenter: parent.verticalCenter
            size: root.metrics.chevronSize
            name: "caret-left"
            color: root.tint
        }

        Icon {
            anchors.verticalCenter: parent.verticalCenter
            size: root.metrics.chevronSize
            name: "caret-right"
            color: root.tint
        }
    }
}

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// A game that another device has, or, without a name, the tile that leads to all those of its
// row.
Item {
    id: root

    required property Metrics metrics
    // As `ShellController.elsewhereGames` and `elsewhereMarks` have them.
    required property var game
    required property var mark
    // How many games the last tile of a row leads to.
    property int total: 0
    property int titleStyle: UiText.Label
    required property bool focused
    readonly property bool leadsToAll: game === undefined

    GameTile {
        anchors.fill: parent
        visible: !root.leadsToAll
        metrics: root.metrics
        name: root.game?.name ?? ""
        cover: root.game?.cover ?? ""
        titleStyle: root.titleStyle
        focused: root.focused

        TileMark {
            visible: [Shell.GameOnDeviceOff, Shell.GameComing, Shell.GameCannotRun, Shell.GameTooRecent].includes(root.mark?.standing)
            metrics: root.metrics
            atRight: root.mark?.standing === Shell.GameOnDeviceOff
            icon: {
                switch (root.mark?.standing) {
                case Shell.GameOnDeviceOff:
                    return "power";
                case Shell.GameComing:
                    return "download-simple";
                default:
                    return "warning-circle";
                }
            }
        }

        ProgressBar {
            visible: (root.mark?.share ?? 0) > 0
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            anchors.margins: root.metrics.space3
            height: root.metrics.sliderTrack
            metrics: root.metrics
            // Seen on any cover.
            color: Tokens.bgElevated
            reducedMotion: Motion.reduced
            share: root.mark?.share ?? 0
        }
    }

    LibraryTile {
        anchors.fill: parent
        visible: root.leadsToAll
        metrics: root.metrics
        games: root.total
        focused: root.focused
    }

    transform: Lift {
        target: root
        focused: root.focused
        focusScale: Tokens.tileFocusScale
    }
}

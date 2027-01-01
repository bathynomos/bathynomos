import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// The earlier saves of a game, beside its cover: the player can go on from any of them.
Item {
    id: root

    required property ShellController shell
    required property Metrics metrics
    // Whether the page has the focus, and its edges answer.
    required property bool active
    readonly property var hints: [
        {
            button: HintBar.Back,
            label: qsTr("Back")
        },
        {
            button: HintBar.Accept,
            label: qsTr("Choose")
        }
    ]

    transform: Nudge {
        id: nudge

        metrics: root.metrics
    }

    RowsPage {
        x: root.metrics.marginX
        y: root.metrics.contentTop
        width: cover.x - root.metrics.space5 - x
        height: root.metrics.contentBottom - y
        metrics: root.metrics
        title: root.shell.optionsGame >= 0 ? root.shell.titleName(root.shell.optionsGame) : ""
        caption: qsTr("When you go on from another save, the one you had is kept here.")
        rows: root.shell.earlierSaves.map(save => ({
                    text: Strings.saveHolder(save),
                    value: Strings.saveFacts(save)
                }))
        focusIndex: root.shell.earlierSavesFocus
        showsFocus: root.active
    }

    GamePicture {
        id: cover

        x: root.metrics.narrow ? root.width - root.metrics.marginX - width : root.width / 2 + root.metrics.space5
        y: root.metrics.contentTop
        width: root.metrics.profileAvatar
        radius: root.metrics.radiusMedium
        metrics: root.metrics
        shell: root.shell
        game: root.shell.optionsGame
    }

    Connections {
        target: root.shell
        enabled: root.active

        function onBoundaryReached(direction) {
            nudge.play(direction);
        }
    }
}

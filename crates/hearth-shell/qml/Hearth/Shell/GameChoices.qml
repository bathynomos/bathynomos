import QtQuick
import Hearth.Design
import Hearth.Shell

// What the details of a game open, beside its art: its earlier saves, or the devices that it can
// be sent to (`docs/design/templates.md`, T3).
Item {
    id: root

    required property ShellController shell
    required property Metrics metrics
    // Whether the page has the focus, and its edges answer.
    required property bool active
    readonly property string title: shell.receiversOpen ? Strings.sendToDevice : Strings.earlierSaves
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
        width: root.width / 2 - x
        height: root.metrics.contentBottom - y
        metrics: root.metrics
        title: root.shell.optionsGame >= 0 ? root.shell.titleName(root.shell.optionsGame) : ""
        rows: root.shell.receiversOpen ? root.shell.receivers.map(receiver => ({
                    text: receiver.name,
                    value: Strings.seen(receiver)
                })) : root.shell.earlierSaves.map(save => ({
                    text: Strings.saveHolder(save),
                    value: Strings.saveFacts(save)
                }))
        focusIndex: root.shell.detailsFocus
        showsFocus: root.active
        description: root.shell.receiversOpen ? "" : qsTr("When you go on from another save, the one that you had is kept here.")
    }

    GameArt {
        shell: root.shell
        metrics: root.metrics
        showsTitle: false
    }

    Connections {
        target: root.shell
        enabled: root.active

        function onBoundaryReached(direction) {
            nudge.play(direction);
        }
    }
}

import QtQuick
import Hearth.Design
import Hearth.Shell

// What can be done with a game of another device, in a panel from the left over "All my games".
OptionsPanel {
    id: root

    readonly property var game: shell.elsewhereOptionsGame

    entries: shell.elsewhereOptions
    focusIndex: shell.elsewhereOptionFocus
    pages: [Shell.GameElsewhereDetails]
    icon: entry => entry === Shell.GetGame ? "download-simple" : "info"
    label: entry => entry === Shell.GetGame ? Strings.getElsewhere(game) : qsTr("Details")

    header: PanelTransferHeader {
        width: parent.width
        metrics: root.metrics
        transfer: ({
                title: root.game.name,
                cover: root.game.cover
            })
        captions: root.game.name === undefined ? [] : [Strings.platform(root.game.platform), Strings.holder(root.game.holder)].filter(caption => caption !== "")
    }
}

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// What can be done with one transfer, in a panel from the left over the page of the
// downloads.
OptionsPanel {
    id: root

    // As `ShellController.transfers` has it.
    readonly property var transfer: shell.optionTransfer

    entries: shell.transferOptions
    focusIndex: shell.transferOptionFocus
    icon: entry => {
        switch (entry) {
        case Shell.PauseTransfer:
        case Shell.PauseAllTransfers:
            return "pause";
        case Shell.PutTransferFirst:
            return "arrow-fat-line-up";
        case Shell.FreeSpaceForTransfer:
            return "hard-drive";
        case Shell.RetryTransfer:
            return "arrow-clockwise";
        case Shell.RemoveTransfer:
            return root.transfer.moves ? "x" : "trash";
        default:
            return "play";
        }
    }

    label: entry => Strings.transferOption(entry, root.transfer)

    header: PanelHeader {
        width: parent.width
        metrics: root.metrics
        name: root.transfer.title ?? ""
        captions: root.transfer.title === undefined ? [] : [Strings.origin(root.shell, root.transfer), Strings.size(root.transfer.total)]

        GameTile {
            width: root.metrics.panelArt
            height: width
            metrics: root.metrics
            name: ""
            cover: root.transfer.cover ?? ""
            showsTitle: false
        }
    }
}

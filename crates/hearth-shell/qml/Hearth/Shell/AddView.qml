pragma ComponentBehavior: Bound

import QtQuick
import Hearth.Design
import Hearth.Shell

// The page "Add": the places games come from, or the list of the transfers
// under way.
Item {
    id: root

    required property ShellController shell
    required property Metrics metrics
    // Whether the focused element is drawn focused.
    required property bool showsFocus
    // Whether the screen has the focus, and its edges answer.
    property bool active: false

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

    function title(): string {
        if (shell.transfersOpen)
            return qsTr("Transfers");
        //: The title of the page that brings games to the console.
        return qsTr("Add");
    }

    function body(): string {
        if (!shell.transfersOpen)
            return qsTr("Choose where your games come from.");
        if (shell.transfers.some(transfer => transfer.fromDrive && transfer.state === Shell.TransferCopying))
            return qsTr("Keep the USB drive connected until the end. You can go back home and play while games are copied.");
        return qsTr("You can go back home and play while games are added.");
    }

    function icon(row: int): string {
        switch (row) {
        case Shell.TransfersRow:
            return "download-simple";
        case Shell.ComputerRow:
        case Shell.AddComputerRow:
            return "desktop-tower";
        default:
            return "usb";
        }
    }

    // `computer` is the one of the row.
    function label(row: int, computer: var): string {
        switch (row) {
        case Shell.TransfersRow:
            //: A row of the page "Add": opens the list of what is being copied to the console.
            return qsTr("Transfers");
        case Shell.ComputerRow:
            return computer?.name ?? "";
        case Shell.AddComputerRow:
            //: A row of the page "Add": plays the games of a computer of the player.
            return qsTr("Add a computer");
        default:
            return qsTr("USB drive");
        }
    }

    function value(row: int, computer: var): string {
        if (row === Shell.TransfersRow)
            return Strings.share(sum("copied"), sum("total"));
        if (row === Shell.ComputerRow)
            return computer ? Strings.gameCount(computer.games) : "";
        if (row === Shell.AddComputerRow)
            return "";
        if (shell.addNewGames < 0)
            return "";
        if (shell.addNewGames === 0 && shell.addPrograms > 0)
            return Strings.toInstall(shell.addPrograms);
        return shell.addNewGames === 0 ? qsTr("No new games") : qsTr("%Ln new games", "", shell.addNewGames);
    }

    // Of all the transfers.
    function sum(name: string): real {
        return shell.transfers.reduce((sum, transfer) => sum + transfer[name], 0);
    }

    StageTemplate {
        id: stage

        anchors.fill: parent
        shell: root.shell
        metrics: root.metrics
        active: root.active
        title: root.title()
        body: root.body()

        Loader {
            anchors.verticalCenter: parent.verticalCenter
            width: parent.width
            height: Math.min(implicitHeight, parent.height)
            sourceComponent: root.shell.transfersOpen ? transfers : origins
        }
    }

    Component {
        id: origins

        Item {
            implicitHeight: rows.contentHeight

            RowList {
                id: rows

                readonly property int firstComputer: root.shell.addRows.indexOf(Shell.ComputerRow)

                anchors.fill: parent
                metrics: root.metrics
                focusIndex: root.shell.addFocus

                Repeater {
                    model: root.shell.addRows

                    delegate: MenuRow {
                        required property int index
                        required property int modelData
                        readonly property var computer: modelData === Shell.ComputerRow ? root.shell.pairedComputers[index - rows.firstComputer] : null

                        y: rows.places[index]?.top ?? 0
                        width: rows.width
                        metrics: root.metrics
                        icon: root.icon(modelData)
                        text: root.label(modelData, computer)
                        value: root.value(modelData, computer)
                        opensPage: true
                        focused: root.showsFocus && index === root.shell.addFocus
                    }
                }
            }

            ScrollIndicator {
                anchors.left: rows.right
                anchors.leftMargin: root.metrics.space4
                height: rows.height
                metrics: root.metrics
                total: rows.contentHeight
                shown: rows.height
                from: rows.contentY
            }
        }
    }

    Component {
        id: transfers

        Item {
            implicitHeight: list.contentHeight

            RowList {
                id: list

                anchors.fill: parent
                metrics: root.metrics
                focusIndex: root.shell.transferFocus

                Repeater {
                    model: root.shell.transfers.length

                    delegate: TransferRow {
                        required property int index

                        y: list.places[index]?.top ?? 0
                        width: list.width
                        metrics: root.metrics
                        transfer: root.shell.transfers[index]
                        focused: root.showsFocus && index === root.shell.transferFocus
                    }
                }
            }

            ScrollIndicator {
                anchors.left: list.right
                anchors.leftMargin: root.metrics.space4
                height: list.height
                metrics: root.metrics
                total: list.contentHeight
                shown: list.height
                from: list.contentY
            }
        }
    }
}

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

    readonly property bool onStore: !shell.transfersOpen && shell.addRows[shell.addFocus] === Shell.StoreRow
    readonly property var hints: {
        const hints = [
            {
                button: HintBar.Back,
                label: qsTr("Back")
            },
            {
                button: HintBar.Accept,
                label: qsTr("Choose")
            }
        ];
        if (!onStore)
            return hints;
        return [
            {
                button: HintBar.Menu,
                label: qsTr("Options")
            },
            ...hints];
    }

    function title(): string {
        if (shell.transfersOpen)
            return qsTr("Transfers");
        //: The title of the page that brings games to the console.
        return qsTr("Add");
    }

    function body(): string {
        if (!shell.transfersOpen)
            return qsTr("Choose where your games and apps come from.");
        if (shell.transfers.some(transfer => transfer.fromDrive && transfer.state === Shell.TransferCopying))
            return qsTr("Keep the USB drive connected until the end. You can go back home and play while games are copied.");
        return qsTr("You can go back home and play while games are added.");
    }

    // Those of the stores need which one it is.
    function label(row: int, store: int): string {
        switch (row) {
        case Shell.TransfersRow:
            //: A row of the page "Add": opens the list of what is being copied to the console.
            return qsTr("Transfers");
        case Shell.StoreRow:
            return shell.addStores[store].name;
        case Shell.HearthAppsRow:
            return Strings.hearthApps;
        case Shell.AllMyGamesRow:
            return Strings.allMyGames;
        case Shell.CataloguesRow:
            //: A row of the page "Add": opens the lists of games and apps that other people publish.
            return qsTr("Catalogues");
        default:
            return qsTr("USB drive");
        }
    }

    function icon(row: int): string {
        switch (row) {
        case Shell.TransfersRow:
            return "download-simple";
        case Shell.StoreRow:
            return "game-controller";
        case Shell.HearthAppsRow:
            return "squares-four";
        case Shell.AllMyGamesRow:
            return "devices";
        case Shell.CataloguesRow:
            return "books";
        default:
            return "usb";
        }
    }

    function value(row: int, store: int): string {
        if (row === Shell.StoreRow) {
            const {
                signedIn,
                player,
                updates
            } = shell.addStores[store];
            if (updates > 0)
                //: On the row of a store: how many of its games on the console have a newer version.
                return qsTr("%Ln updates", "", updates);
            return signedIn ? player : qsTr("Not signed in");
        }
        if (row === Shell.TransfersRow)
            return Strings.share(sum("copied"), sum("total"));
        if (row === Shell.AllMyGamesRow)
            return shell.elsewhereGames.length > 0 ? Strings.gameCount(shell.elsewhereGames.length) : "";
        if (row !== Shell.UsbDriveRow)
            return "";
        if (shell.addNewGames < 0)
            return "";
        if (shell.addNewGames === 0 && shell.addPrograms > 0)
            return Strings.toInstall(shell.addPrograms);
        const catalogues = shell.catalogues.filter(catalogue => catalogue.standing === Shell.CatalogueOnDrive).length;
        if (shell.addNewGames === 0 && catalogues > 0)
            return Strings.toAdd(catalogues);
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

        Column {
            Repeater {
                model: root.shell.addRows

                delegate: MenuRow {
                    required property int index
                    required property int modelData
                    // Among the stores, whose rows follow each other.
                    readonly property int store: index - root.shell.addRows.indexOf(Shell.StoreRow)

                    width: stage.controlWidth
                    metrics: root.metrics
                    icon: root.icon(modelData)
                    text: root.label(modelData, store)
                    value: root.value(modelData, store)
                    opensPage: true
                    focused: root.showsFocus && index === root.shell.addFocus
                }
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

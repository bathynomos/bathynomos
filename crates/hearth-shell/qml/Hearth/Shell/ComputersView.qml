import QtQuick
import Hearth.Design
import Hearth.Shell

// The pages about the computers whose games are played here.
Item {
    id: root

    required property ShellController shell
    required property Metrics metrics
    // Whether the focused element is drawn focused.
    required property bool showsFocus
    // Whether the screen has the focus, and its edges answer.
    property bool active: false

    readonly property var hints: {
        switch (shell.computersPage) {
        case Shell.ComputerSearchPage:
            return search.hints;
        case Shell.ComputerPage:
            return computer.hints;
        case Shell.ComputerPairingPage:
            return pairing.hints;
        case Shell.ComputerGamesPage:
            return games.hints;
        default:
            return [
                {
                    button: HintBar.Back,
                    label: qsTr("Back")
                }
            ];
        }
    }

    ComputerSearch {
        id: search

        anchors.fill: parent
        visible: root.shell.computersPage === Shell.ComputerSearchPage
        shell: root.shell
        metrics: root.metrics
        showsFocus: root.showsFocus
        active: root.active && visible
    }

    ComputerHelp {
        anchors.fill: parent
        visible: root.shell.computersPage === Shell.ComputerHelpPage
        shell: root.shell
        metrics: root.metrics
        active: root.active && visible
    }

    ComputerPage {
        id: computer

        anchors.fill: parent
        visible: root.shell.computersPage === Shell.ComputerPage
        shell: root.shell
        metrics: root.metrics
        showsFocus: root.showsFocus
        active: root.active && visible
    }

    ComputerPairing {
        id: pairing

        anchors.fill: parent
        visible: root.shell.computersPage === Shell.ComputerPairingPage
        shell: root.shell
        metrics: root.metrics
        showsFocus: root.showsFocus
        active: root.active && visible
    }

    ComputerGames {
        id: games

        anchors.fill: parent
        visible: root.shell.computersPage === Shell.ComputerGamesPage
        shell: root.shell
        metrics: root.metrics
        showsFocus: root.showsFocus
        active: root.active && visible
    }
}

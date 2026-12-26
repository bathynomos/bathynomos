import QtQuick
import Hearth.Design
import Hearth.Shell

// The choice of the games of a computer, from asking it what it offers to
// adding them.
StageTemplate {
    id: root

    // Whether the focused element is drawn focused.
    required property bool showsFocus

    readonly property int state: shell.gamesStep
    readonly property bool failed: [Shell.NoGamesOffered, Shell.GamesUnreachable, Shell.GamesNotPaired, Shell.GamesUnreadable].includes(state)
    readonly property int focusedGame: shell.computersFocus
    readonly property var hints: {
        const back = {
            button: HintBar.Back,
            label: qsTr("Back")
        };
        const accept = label => [back,
            {
                button: HintBar.Accept,
                label: label
            }
        ];
        if (failed)
            return accept(action);
        if (state !== Shell.GamesChoice)
            return [back];
        if (focusedGame < 0)
            return accept(choice.confirmation);
        //: Whether the focused game is among those to add.
        return accept(choice.games[focusedGame]?.included ? qsTr("Exclude") : qsTr("Include"));
    }

    icon: failed ? "desktop-tower" : ""
    title: {
        switch (state) {
        case Shell.GamesReading:
            return qsTr("Reading the games");
        case Shell.GamesAdding:
            return qsTr("Adding games");
        case Shell.NoGamesOffered:
            return qsTr("No games found");
        case Shell.GamesUnreachable:
            return qsTr("The computer doesn't answer");
        case Shell.GamesNotPaired:
            return qsTr("The computer no longer knows this console");
        case Shell.GamesUnreadable:
            return qsTr("The games can't be read");
        default:
            return qsTr("Choose games");
        }
    }
    titleLines: 3
    body: {
        switch (state) {
        case Shell.NoGamesOffered:
            return qsTr("Add games to Sunshine on the computer, then try again.");
        case Shell.GamesUnreachable:
            return qsTr("Turn it on, then try again.");
        case Shell.GamesNotPaired:
            return Strings.pairAgainToPlay;
        case Shell.GamesUnreadable:
            return qsTr("Check Sunshine on the computer, then try again.");
        case Shell.GamesChoice:
            //: %1 is the name of a computer.
            return qsTr("On %1. The games you add appear on home, and run on that computer.").arg(shell.computerName);
        default:
            //: Where the games are: %1 is the name of a computer.
            return qsTr("On %1.").arg(shell.computerName);
        }
    }
    action: !failed ? "" : state === Shell.GamesNotPaired ? Strings.pairAgain : qsTr("Try again")
    actionFocused: showsFocus

    ProgressBar {
        anchors.verticalCenter: parent.verticalCenter
        visible: [Shell.GamesReading, Shell.GamesAdding].includes(root.state)
        width: parent.width
        metrics: root.metrics
        share: -1
        reducedMotion: root.shell.reducedMotion
    }

    ComputerGamesChoice {
        id: choice

        anchors.fill: parent
        visible: root.state === Shell.GamesChoice
        metrics: root.metrics
        shell: root.shell
        showsFocus: root.showsFocus
    }
}

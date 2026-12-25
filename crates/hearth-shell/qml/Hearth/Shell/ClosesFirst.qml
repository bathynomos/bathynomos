import QtQuick
import Hearth.Design
import Hearth.Shell

// What is open and closes for a program to open in its place, and what that loses; hidden
// when nothing is.
UiText {
    id: root

    required property ShellController shell
    readonly property int openGame: shell.sessionGame
    readonly property string openInstaller: shell.sessionInstaller.title ?? ""

    visible: text !== ""
    color: Tokens.textSecondary
    wrapMode: Text.Wrap
    text: {
        if (openInstaller !== "")
            //: %1 is the title of a game being installed.
            return qsTr("The installation of %1 stops first.").arg(openInstaller);
        if (openGame < 0)
            return "";
        const name = shell.titleName(openGame);
        const lost = Strings.lostByClosing(shell.saveError, name, shell.titleIsApp(openGame));
        //: %1 is the title of the open game or app.
        return (qsTr("%1 closes first.").arg(name) + " " + lost).trim();
    }
}

import QtQuick
import Hearth.Design
import Hearth.Shell

// Closing the game that is open on a computer, to play another one of it.
QuestionDialog {
    id: root

    readonly property int game: shell.dialogTarget

    shown: shell.homeDialog === Shell.CloseThereDialog
    focusIndex: shell.homeDialogFocus
    //: A button: closes the game open on the computer, to play another.
    confirmation: qsTr("Close and play")

    DialogHeader {
        width: parent.width
        metrics: root.metrics
        title: {
            const other = root.shell.otherGameThere;
            //: %1 is the title of the game open on a computer.
            return other !== "" ? qsTr("Close %1?").arg(other) : qsTr("Close the game open there?");
        }
        //: Why the open game must close: %1 is the title of the other game.
        subtitle: qsTr("To play %1").arg(root.game >= 0 ? root.shell.titleName(root.game) : "")
        subtitlePicture: GamePicture {
            width: root.metrics.rowArt
            radius: root.metrics.radiusSmall
            metrics: root.metrics
            shell: root.shell
            game: root.game
        }
    }

    UiText {
        width: parent.width
        metrics: root.metrics
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        //: %1 is the name of a computer.
        text: qsTr("It is open on %1. Progress since the game's last save will be lost.").arg(root.shell.startComputer)
    }
}

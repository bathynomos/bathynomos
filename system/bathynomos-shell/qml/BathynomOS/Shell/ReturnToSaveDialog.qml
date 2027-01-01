import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// Going on from an earlier save of a game, over their list.
QuestionDialog {
    id: root

    readonly property var save: shell.saveToReturnTo

    shown: shell.homeDialog === Shell.ReturnToSaveDialog
    focusIndex: shell.homeDialogFocus
    //: A button: the game goes on from the earlier save that the dialog is about.
    confirmation: qsTr("Use this save")

    DialogHeader {
        width: parent.width
        metrics: root.metrics
        title: qsTr("Go on from this save?")
        subtitle: root.save.written === undefined ? "" : `${Strings.saveHolder(root.save)} · ${Strings.saveFacts(root.save)}`

        GamePicture {
            width: root.metrics.dialogArt
            radius: root.metrics.radiusMedium
            metrics: root.metrics
            shell: root.shell
            game: root.shell.optionsGame
        }
    }

    UiText {
        width: parent.width
        metrics: root.metrics
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        //: "Earlier saves" is the name of a page of a game.
        text: qsTr("The save that you have now is kept in Earlier saves.")
    }
}

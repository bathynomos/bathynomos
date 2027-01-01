import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// The player comes back to a game that they went on with on another console: they go on from
// there, for which the game closes, or from where it is here.
DialogTemplate {
    id: root

    readonly property string elsewhere: shell.furtherConsole

    shown: shell.homeDialog === Shell.WentFurtherDialog
    spacing: metrics.narrow ? metrics.space3 : metrics.space5
    hints: [
        {
            button: HintBar.Back,
            label: Strings.cancel
        },
        {
            button: HintBar.Accept,
            label: buttons.labels[root.shell.homeDialogFocus] ?? ""
        }
    ]

    DialogHeader {
        width: parent.width
        metrics: root.metrics
        //: %1 is the name of a console.
        title: qsTr("You went further on %1").arg(root.elsewhere)
        subtitle: root.shell.dialogTarget >= 0 ? root.shell.titleName(root.shell.dialogTarget) : ""

        GamePicture {
            width: root.metrics.dialogArt
            radius: root.metrics.radiusMedium
            metrics: root.metrics
            shell: root.shell
            game: root.shell.dialogTarget
        }
    }

    UiText {
        width: parent.width
        metrics: root.metrics
        textStyle: root.metrics.narrow ? UiText.Label : UiText.Body
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        text: qsTr("With that save, the game starts again. What you haven't saved here is lost.")
    }

    DialogButtons {
        id: buttons

        width: parent.width
        metrics: root.metrics
        //: What the player chooses for a game that is open here and went further on another console: to go on with it as it is here, or to take the save of the other one.
        labels: [qsTr("Continue here"), qsTr("Use that save")]
        focusIndex: root.active ? root.shell.homeDialogFocus : -1
    }
}

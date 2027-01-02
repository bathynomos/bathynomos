import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// Another console sends a game to this one: the player takes it or not.
DialogTemplate {
    id: root

    readonly property var game: shell.proposedGame

    shown: shell.homeDialog === Shell.TakeGameDialog
    spacing: metrics.narrow ? metrics.space3 : metrics.space5
    hints: {
        const back = {
            button: HintBar.Back,
            label: buttons.labels[0]
        };
        // A on the first button reads the same as B.
        return shell.homeDialogFocus === 0 ? [back] : [back,
            {
                button: HintBar.Accept,
                label: buttons.labels[1]
            }
        ];
    }

    DialogHeader {
        width: parent.width
        metrics: root.metrics
        title: Strings.sendsGame(root.game.console ?? "")
        subtitle: root.game.title ?? ""

        GameTile {
            width: root.metrics.dialogArt
            height: width
            radius: root.metrics.radiusMedium
            metrics: root.metrics
            name: root.game.title ?? ""
            cover: root.game.cover ?? ""
            showsTitle: false
        }
    }

    UiText {
        width: parent.width
        metrics: root.metrics
        textStyle: root.metrics.narrow ? UiText.Label : UiText.Body
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        //: About a game that another console sends: %1 is its size, such as "734 MB".
        text: qsTr("It will take up %1 on this console.").arg(Strings.size(root.game.size ?? 0))
    }

    DialogButtons {
        id: buttons

        width: parent.width
        metrics: root.metrics
        //: What the player answers when another console sends them a game.
        labels: [qsTr("Decline"), qsTr("Accept")]
        focusIndex: root.active ? root.shell.homeDialogFocus : -1
    }
}

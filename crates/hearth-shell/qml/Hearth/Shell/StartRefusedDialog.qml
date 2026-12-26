import QtQuick
import Hearth.Design
import Hearth.Shell

// Tells why a computer does not show a game, and offers to try again or to pair
// it again.
DialogTemplate {
    id: root

    readonly property int refusal: shell.startRefusal
    readonly property string confirmation: refusal === Shell.StartNotPaired ? Strings.pairAgain : qsTr("Try again")

    shown: shell.homeDialog === Shell.StartRefusedDialog
    hints: {
        const cancel = {
            button: HintBar.Back,
            label: Strings.cancel
        };
        // A on Cancel reads the same as B.
        return shell.homeDialogFocus === 1 ? [cancel] : [cancel,
            {
                button: HintBar.Accept,
                label: confirmation
            }
        ];
    }

    Column {
        width: parent.width
        spacing: root.metrics.space3

        UiText {
            width: parent.width
            metrics: root.metrics
            textStyle: UiText.Title
            wrapMode: Text.Wrap
            text: {
                switch (root.refusal) {
                case Shell.StartNotPaired:
                    //: %1 is the name of a computer.
                    return qsTr("%1 no longer knows this console").arg(root.shell.startComputer);
                case Shell.StartNotShown:
                    //: %1 is the name of a computer.
                    return qsTr("%1 can't show games right now").arg(root.shell.startComputer);
                default:
                    //: %1 is the name of a computer.
                    return qsTr("%1 doesn't answer").arg(root.shell.startComputer);
                }
            }
        }

        UiText {
            width: parent.width
            metrics: root.metrics
            color: Tokens.textSecondary
            wrapMode: Text.Wrap
            text: {
                switch (root.refusal) {
                case Shell.StartNotPaired:
                    return Strings.pairAgainToPlay;
                case Shell.StartNotShown:
                    return qsTr("Check that its screen is on and that you are signed in to it.");
                default:
                    return qsTr("It is off, or not on the same network as the console.");
                }
            }
        }
    }

    DialogButtons {
        width: parent.width
        metrics: root.metrics
        labels: [root.confirmation, Strings.cancel]
        focusIndex: root.active ? root.shell.homeDialogFocus : -1
    }
}

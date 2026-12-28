pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// Installing a game again, whose questions the player answers with a pointer, over the
// options of its transfer.
QuestionDialog {
    id: root

    readonly property int openGame: shell.sessionGame
    readonly property string openInstaller: shell.sessionInstaller.title ?? ""

    // What a button of the controller does to the pointer.
    component PointerButton: Row {
        id: line

        required property int place
        required property string use

        spacing: root.metrics.space3

        ControllerGlyph {
            anchors.verticalCenter: parent.verticalCenter
            place: line.place
            buttonLabels: root.shell.buttonLabels
            size: root.metrics.glyphSize
            color: Tokens.textPrimary
        }

        UiText {
            anchors.verticalCenter: parent.verticalCenter
            metrics: root.metrics
            text: line.use
        }
    }

    shown: shell.homeDialog === Shell.OpenInstallerDialog
    focusIndex: shell.homeDialogFocus
    confirmation: qsTr("Install")

    DialogHeader {
        width: parent.width
        metrics: root.metrics
        titleLines: root.metrics.narrow ? 1 : 2
        //: %1 is the title of a game.
        title: qsTr("Install %1?").arg(root.shell.optionTransfer.title ?? "")
    }

    Column {
        width: parent.width
        spacing: root.metrics.space3

        UiText {
            width: parent.width
            metrics: root.metrics
            color: Tokens.textSecondary
            wrapMode: Text.Wrap
            text: qsTr("The left stick moves a pointer. Hold HOME for a keyboard.")
        }

        Row {
            spacing: root.metrics.space6

            PointerButton {
                place: root.shell.confirmsRight ? Controller.RightButton : Controller.BottomButton
                //: What a button of the controller does to a pointer, as the left button of a mouse.
                use: qsTr("Click")
            }

            PointerButton {
                place: Controller.LeftButton
                //: What a button of the controller does to a pointer, as the right button of a mouse.
                use: qsTr("Right click")
            }
        }
    }

    UiText {
        width: parent.width
        visible: text !== ""
        metrics: root.metrics
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        text: {
            if (root.openInstaller !== "")
                return qsTr("The installation under way stops first.");
            if (root.openGame < 0)
                return "";
            const app = root.shell.titleIsApp(root.openGame);
            if (root.shell.saveError !== Shell.NoSaveError)
                return Strings.lostByClosing(root.shell.saveError, root.shell.titleName(root.openGame), app);
            return app ? qsTr("The open app closes first.") : qsTr("The open game closes. Progress since its last save will be lost.");
        }
    }
}

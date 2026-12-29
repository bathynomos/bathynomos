import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// Asks before developer mode turns on, and before an engine that the player brings
// is added, replaced or removed, or a copy stopped.
QuestionDialog {
    id: root

    readonly property string engine: shell.askedEngine
    // Under the question about an engine that is added.
    readonly property string access: shell.askedEngineNetwork ? `\n${Strings.usesNetwork}` : ""

    shown: shell.homeDialog === Shell.EngineDialog
    focusIndex: shell.homeDialogFocus
    spacing: root.metrics.narrow ? root.metrics.space3 : root.metrics.space5
    confirmation: {
        switch (shell.engineQuestion) {
        case Shell.AddEngine:
            //: A button: adds an engine to the console.
            return qsTr("Add");
        case Shell.ReplaceEngine:
            //: A button: replaces an engine by the one of a USB drive.
            return qsTr("Replace");
        case Shell.StopEngine:
        case Shell.StopFiles:
            //: A button: stops copying an engine, or the files that it needs.
            return qsTr("Stop");
        case Shell.RemoveEngine:
            //: A button: removes an engine from the console.
            return qsTr("Remove");
        default:
            return Strings.turnOn;
        }
    }

    UiText {
        width: parent.width
        metrics: root.metrics
        textStyle: UiText.Title
        wrapMode: Text.Wrap
        text: {
            switch (root.shell.engineQuestion) {
            case Shell.AddEngine:
                //: %1 is the name of an engine.
                return qsTr("Add %1?").arg(root.engine);
            case Shell.ReplaceEngine:
                //: %1 is the name of an engine.
                return qsTr("Replace %1?").arg(root.engine);
            case Shell.StopEngine:
                //: %1 is the name of an engine.
                return qsTr("Stop adding %1?").arg(root.engine);
            case Shell.StopFiles:
                return qsTr("Stop importing files?");
            case Shell.RemoveEngine:
                //: %1 is the name of an engine.
                return qsTr("Remove %1?").arg(root.engine);
            default:
                return qsTr("Turn on developer mode?");
            }
        }
    }

    UiText {
        width: parent.width
        metrics: root.metrics
        textStyle: root.metrics.narrow ? UiText.Label : UiText.Body
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        text: {
            switch (root.shell.engineQuestion) {
            case Shell.AddEngine:
                return qsTr("BathynomOS doesn't check it. An engine that needs a keyboard or a mouse can't be used.") + root.access;
            case Shell.ReplaceEngine:
                return qsTr("Its files, your games and your saves stay.") + root.access;
            case Shell.StopEngine:
                return qsTr("What was copied is deleted.");
            case Shell.StopFiles:
                return qsTr("The files already copied stay.");
            case Shell.RemoveEngine:
                return qsTr("What it keeps on the console is deleted. Its games stay on the console with their saves, and can't be played until another engine runs them.");
            default:
                return qsTr("BathynomOS doesn't check the engines that you add. They run apart from your other games and their saves. Some use the network.");
            }
        }
    }
}

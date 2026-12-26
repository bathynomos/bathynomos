import QtQuick
import Hearth.Design
import Hearth.Shell

// Pairs with a computer: the digits to type there, until they are.
StageTemplate {
    id: root

    // Whether the button is drawn focused.
    required property bool showsFocus

    readonly property int state: shell.pairingStep
    readonly property bool failed: [Shell.PairingUnreachable, Shell.PairingRefused].includes(state)
    readonly property bool showsDigits: state === Shell.PairingShowsDigits
    readonly property string retry: qsTr("Try again")
    readonly property var hints: {
        const back = {
            button: HintBar.Back,
            label: qsTr("Back")
        };
        return failed ? [back,
            {
                button: HintBar.Accept,
                label: retry
            }
        ] : [back];
    }

    icon: failed ? "desktop-tower" : ""
    title: {
        if (failed)
            //: %1 is the name of a computer, or its address.
            return qsTr("Couldn't pair with %1").arg(shell.computerName);
        //: %1 is the name of a computer, or its address.
        return qsTr("Pair with %1").arg(shell.computerName);
    }
    titleLines: 3
    body: {
        switch (state) {
        case Shell.PairingUnreachable:
            return qsTr("It doesn't answer. Check that it is on, that Sunshine is open on it, and that it is on the same network as the console.");
        case Shell.PairingRefused:
            return qsTr("The computer refused, or stopped answering.");
        case Shell.PairingShowsDigits:
            //: PIN and Send are what the page of Sunshine reads, in the language of the browser.
            return qsTr("On the computer, open https://localhost:47990 and choose PIN. Type these digits there, with a name for this console, then choose Send.");
        default:
            return qsTr("The console is contacting the computer.");
        }
    }
    warning: {
        if (!showsDigits)
            return "";
        switch (shell.digitsRenewal) {
        case Shell.AfterWrongDigits:
            return qsTr("The digits typed weren't the right ones. Type these new ones.");
        case Shell.AfterExpiry:
            return qsTr("The digits before no longer work. Type these new ones.");
        default:
            return "";
        }
    }
    action: failed ? retry : ""
    actionFocused: showsFocus

    Column {
        anchors.verticalCenter: parent.verticalCenter
        visible: !root.failed
        width: parent.width
        spacing: root.metrics.space5

        UiText {
            visible: root.showsDigits
            metrics: root.metrics
            textStyle: UiText.Display
            font.features: {
                "tnum": 1
            }
            text: Array.from(root.shell.pairingDigits).join(" ")
        }

        WaitingLine {
            width: parent.width
            metrics: root.metrics
            text: root.showsDigits ? qsTr("Waiting for the computer…") : Strings.connecting
        }
    }
}

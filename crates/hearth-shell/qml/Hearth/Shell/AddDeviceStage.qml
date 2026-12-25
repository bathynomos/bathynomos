import QtQuick
import Hearth.Design
import Hearth.Shell

// Adds a phone, a tablet or a computer to "My devices": the code to scan, and
// what to type on a device without a camera.
StageTemplate {
    id: root

    // Whether the button is drawn focused.
    required property bool showsFocus
    readonly property bool ended: [Shell.CodeSpent, Shell.CannotInvite].includes(shell.inviting)
    readonly property var hints: {
        const back = {
            button: HintBar.Back,
            label: qsTr("Back")
        };
        return ended ? [back,
            {
                button: HintBar.Accept,
                label: action
            }
        ] : [back];
    }

    stacked: false
    icon: shell.inviting === Shell.CannotInvite ? "warning-circle" : ""
    title: {
        switch (shell.inviting) {
        case Shell.CodeSpent:
            return qsTr("Too many wrong codes");
        case Shell.CannotInvite:
            return qsTr("Couldn't make a code");
        default:
            return Strings.addDevice;
        }
    }
    body: {
        switch (shell.inviting) {
        case Shell.CodeSpent:
            return qsTr("The last code no longer works.");
        case Shell.CannotInvite:
            return qsTr("Check that the console is connected to your network.");
        case Shell.ShowsCode:
            //: The address and six digits follow, each on its line.
            return qsTr("Scan the code with a device on the same network. Without a camera, open this address in its browser and type the code:");
        default:
            return "";
        }
    }
    address: shell.invitationAddress
    code: shell.invitationCode
    action: {
        switch (shell.inviting) {
        case Shell.CodeSpent:
            return qsTr("Show a new code");
        case Shell.CannotInvite:
            return qsTr("Try again");
        default:
            return "";
        }
    }
    actionFocused: showsFocus

    Item {
        width: parent.width
        height: parent.height

        QrCode {
            // Whole pixels keep its edges sharp.
            x: Math.round((parent.width - width) / 2)
            y: Math.round((parent.height - height) / 2)
            metrics: root.metrics
            size: Math.min(root.metrics.qrCodeSize, parent.width, parent.height)
            text: root.shell.invitationLink
        }

        Spinner {
            anchors.centerIn: parent
            visible: root.shell.inviting === Shell.WaitsForCode
            metrics: root.metrics
        }
    }
}

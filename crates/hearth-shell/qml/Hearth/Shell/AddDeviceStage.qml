pragma ComponentBehavior: Bound

import QtQuick
import Hearth.Design
import Hearth.Shell

// Adds a console or a server to those of the player: the ones found, the digits that both
// screens show, then what it is added as.
StageTemplate {
    id: root

    // Whether what is focused is drawn focused.
    required property bool showsFocus

    readonly property var device: shell.addingDevice
    readonly property int step: device.step
    readonly property var choices: shell.addingChoices
    readonly property int focusIndex: shell.settingsPlace === Shell.AtAddingDevice ? shell.settingsPageFocus : -1
    readonly property int focusedChoice: choices[focusIndex]?.choice ?? -1
    readonly property bool looks: step === Shell.LookingForDevices
    readonly property bool compares: step === Shell.ComparingDigits
    readonly property bool waits: [Shell.MeetingDevice, Shell.WaitingForOtherDevice, Shell.KeepingDevice].includes(step)
    readonly property bool failed: step === Shell.DeviceNotAdded
    readonly property var hints: {
        const back = {
            button: HintBar.Back,
            label: looks || failed ? qsTr("Back") : Strings.cancel
        };
        return focusIndex < 0 ? [back] : [back,
            {
                button: HintBar.Accept,
                label: looks ? qsTr("Choose") : label(choices[focusIndex])
            }
        ];
    }

    function label(choice) {
        switch (choice.choice) {
        case Shell.DigitsAreTheSame:
            return qsTr("The digits are the same");
        case Shell.DigitsDiffer:
            return qsTr("They differ");
        case Shell.AddToHome:
            //: What a device is added as: the player's own.
            return device.server ? qsTr("Add") : qsTr("My console");
        case Shell.AddAsFriend:
            return qsTr("A friend's console");
        case Shell.LookAgain:
            return qsTr("Try again");
        default:
            return "";
        }
    }

    function failureTitle(failure) {
        switch (failure) {
        case Shell.DeviceDigitsDiffer:
            return qsTr("The digits differ");
        case Shell.DeviceRefused:
            return qsTr("The other device gave up");
        case Shell.DeviceIsThisConsole:
            return qsTr("Both are the same console");
        case Shell.DeviceLost:
            return qsTr("The other device doesn't answer any more");
        case Shell.NoDeviceThere:
            return qsTr("Nothing answers at this address");
        case Shell.DeviceInAnotherHome:
            //: %1 is the name of the device that was to be added.
            return qsTr("%1 already shares with other devices").arg(device.name);
        default:
            return qsTr("The device couldn't be added");
        }
    }

    function failureBody(failure) {
        switch (failure) {
        case Shell.DeviceDigitsDiffer:
            return qsTr("Nothing was added. Check that you chose the right console, then try again.");
        case Shell.DeviceRefused:
            return qsTr("Nothing was added.");
        case Shell.DeviceIsThisConsole:
            return qsTr("One is a copy of the other. To add it, first reset it: in Settings, choose System, then Factory reset.");
        case Shell.DeviceLost:
        case Shell.NoDeviceThere:
            return qsTr("Check that it is on, connected to the network, and that “Add a console” is open on it.");
        case Shell.DeviceInAnotherHome:
            //: “My devices” and “Stop sharing” are the names of a page and of a row on it.
            return qsTr("On the other console, open “My devices” and choose “Stop sharing”. Then try again.");
        default:
            return qsTr("Something went wrong on this console. Try again.");
        }
    }

    icon: failed ? "warning-circle" : ""
    titleLines: 4
    title: {
        switch (step) {
        case Shell.ComparingDigits:
            return qsTr("Are the digits the same on both screens?");
        case Shell.WaitingForOtherDevice:
            //: %1 is the name of the device being added.
            return qsTr("Answer on %1 too").arg(device.name);
        case Shell.AskingDeviceKind:
            if (device.server) {
                //: %1 is the name of the device being added.
                return qsTr("Add %1 to your devices?").arg(device.name);
            }
            //: %1 is the name of the console being added.
            return qsTr("Add %1 as a console?").arg(device.name);
        case Shell.DeviceNotAdded:
            return failureTitle(device.failure);
        default:
            return Strings.addConsole;
        }
    }
    body: {
        switch (step) {
        case Shell.LookingForDevices:
            //: “My devices” and “Add a console” are the names of pages.
            return qsTr("On the other console, open Settings, then Network, “My devices” and “Add a console”.");
        case Shell.ComparingDigits:
            //: %1 is the name of the device being added.
            return qsTr("%1 shows six digits too. If they differ, another device is in between: don't add it.").arg(device.name);
        case Shell.WaitingForOtherDevice:
            return qsTr("Say there that the digits are the same.");
        case Shell.AskingDeviceKind:
            if (device.server)
                return qsTr("It will keep the saves of the players you choose, even while your consoles are off.");
            return focusedChoice === Shell.AddAsFriend ? qsTr("You will be able to send games to each other. No save is shared.") : qsTr("It will receive the saves of the players you choose.");
        case Shell.DeviceNotAdded:
            return failureBody(device.failure);
        default:
            return "";
        }
    }

    Item {
        visible: root.looks
        anchors.verticalCenter: parent.verticalCenter
        width: parent.width
        height: devices.y + devices.height

        UiText {
            id: header

            x: root.metrics.rowPadding
            metrics: root.metrics
            textStyle: UiText.Caption
            color: Tokens.textTertiary
            text: qsTr("Consoles found")
        }

        RowList {
            id: devices

            anchors.top: header.bottom
            anchors.topMargin: root.metrics.space2
            width: parent.width
            height: Math.min(contentHeight, Math.max(0, root.height - 2 * root.metrics.contentTop - y))
            metrics: root.metrics
            focusIndex: root.focusIndex

            Repeater {
                model: root.looks ? root.choices : []

                delegate: MenuRow {
                    id: choice

                    required property int index
                    required property var modelData
                    readonly property bool asksAddress: modelData.choice === Shell.TypeDeviceAddress

                    // The search goes on under the devices found, until one is chosen.
                    gapAbove: asksAddress ? choice.height : 0
                    y: devices.places[index]?.top ?? 0
                    width: devices.width
                    metrics: root.metrics
                    icon: asksAddress ? "keyboard" : "device-tablet"
                    text: asksAddress ? qsTr("Not found? Type its address") : modelData.name
                    textLines: asksAddress ? 2 : 1
                    focused: index === root.focusIndex && root.showsFocus

                    Row {
                        visible: choice.asksAddress
                        x: root.metrics.rowPadding
                        y: -(choice.gapAbove + height) / 2
                        spacing: root.metrics.iconGap

                        Spinner {
                            metrics: root.metrics
                            size: root.metrics.iconRow
                            color: Tokens.textTertiary
                        }

                        UiText {
                            anchors.verticalCenter: parent.verticalCenter
                            metrics: root.metrics
                            color: Tokens.textTertiary
                            text: qsTr("Searching…")
                        }
                    }
                }
            }
        }
    }

    Column {
        visible: !root.looks
        anchors.verticalCenter: parent.verticalCenter
        width: parent.width
        spacing: root.metrics.space6

        UiText {
            visible: root.compares
            width: parent.width
            metrics: root.metrics
            textStyle: UiText.Display
            font.pixelSize: 2 * root.metrics.displaySize
            // On a narrow screen with large text.
            fontSizeMode: Text.HorizontalFit
            minimumPixelSize: root.metrics.displaySize
            lineHeight: 2 * root.metrics.displayLine
            font.features: {
                "tnum": 1
            }
            // Read out by threes.
            text: `${root.device.digits.slice(0, 3)}\u2002${root.device.digits.slice(3)}`
        }

        ButtonStack {
            visible: !root.waits
            width: parent.width
            metrics: root.metrics
            labels: root.looks ? [] : root.choices.map(choice => root.label(choice))
            focusIndex: root.showsFocus ? root.focusIndex : -1
        }

        Row {
            visible: root.waits
            width: parent.width
            spacing: root.metrics.iconGap

            Spinner {
                id: spinner

                metrics: root.metrics
                size: root.metrics.iconSize
                color: Tokens.textSecondary
            }

            UiText {
                // Its first line is level with the spinner.
                topPadding: (spinner.height - root.metrics.bodyLine) / 2
                width: parent.width - spinner.width - parent.spacing
                metrics: root.metrics
                color: Tokens.textSecondary
                wrapMode: Text.Wrap
                text: {
                    switch (root.step) {
                    case Shell.MeetingDevice:
                        //: %1 is the name of the device being added, or its address.
                        return qsTr("Connecting to %1…").arg(root.device.name);
                    case Shell.WaitingForOtherDevice:
                        return Strings.waitForDevice;
                    default:
                        //: %1 is the name of the device being added.
                        return qsTr("Adding %1…").arg(root.device.name);
                    }
                }
            }
        }
    }
}

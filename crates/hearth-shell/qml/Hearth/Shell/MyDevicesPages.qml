import QtQuick
import Hearth.Design
import Hearth.Shell

// Settings > Network > My devices: the consoles and the server that share with this one,
// and the pages of a device, of its removal and of a player that nobody recognised.
Item {
    id: root

    required property ShellController shell
    required property Metrics metrics
    required property bool showsFocus

    readonly property bool inList: shell.settingsPlace === Shell.AtMyDevices
    readonly property bool inDevice: shell.settingsPlace === Shell.AtHomeDevice
    readonly property bool inRemoval: shell.settingsPlace === Shell.AtRemovingDevice
    readonly property bool inPlayer: shell.settingsPlace === Shell.AtUnknownPlayer
    readonly property bool isOpen: inList || inDevice || inRemoval || inPlayer
    readonly property int focusedRow: isOpen ? shell.settingsPageFocus : -1
    readonly property var device: shell.homeDevice
    readonly property string playerName: inPlayer ? Strings.profileName(shell.unknownPlayer.profile) : ""
    readonly property string playsOn: inPlayer ? shell.unknownPlayer.playsOn : ""
    // The value of the toggle that has the focus; undefined on another row.
    readonly property var focusedToggle: {
        if (inList && shell.myDevices[focusedRow]?.row === Shell.ShowGamesRow)
            return shell.myDevices[focusedRow].on;
        return inRemoval ? shell.addedDevices[focusedRow]?.stays : undefined;
    }
    readonly property string choice: focusedToggle === undefined ? qsTr("Choose") : Strings.switches(focusedToggle)

    function header(row) {
        switch (row) {
        case Shell.UnknownPlayerRow:
            //: The header of the players of other consoles that this one does not know yet.
            return qsTr("New players");
        case Shell.HomeDeviceRow:
        case Shell.AddHomeDeviceRow:
            //: The header of the consoles and of the server that belong to the player.
            return qsTr("At home");
        case Shell.FriendConsoleRow:
            return qsTr("Friends' consoles");
        default:
            return qsTr("This console");
        }
    }

    function listed(entry) {
        switch (entry.row) {
        case Shell.UnknownPlayerRow:
            return {
                text: Strings.profileName(entry.player.profile),
                value: entry.player.playsOn === "" ? qsTr("Plays on this console") :
                    //: %1 is the name of a console.
                    qsTr("Plays on %1").arg(entry.player.playsOn),
                opensPage: true
            };
        case Shell.HomeDeviceRow:
            return {
                icon: Strings.homeDeviceIcon(entry.device),
                text: entry.device.name,
                value: entry.device.undecided ? Strings.waitsForAnswer : Strings.seen(entry.device),
                opensPage: true
            };
        case Shell.FriendConsoleRow:
            return {
                icon: Strings.homeDeviceIcon(entry.device),
                text: entry.device.name,
                value: Strings.seen(entry.device),
                opensPage: true
            };
        case Shell.AddHomeDeviceRow:
            return {
                text: Strings.addConsole,
                opensPage: true
            };
        case Shell.ConsoleNameRow:
            return {
                text: qsTr("Name"),
                value: entry.device.name
            };
        case Shell.ShowGamesRow:
            return {
                text: qsTr("Show its games to the other devices"),
                toggles: true,
                on: entry.on
            };
        default:
            return {
                text: Strings.stopSharing
            };
        }
    }

    // The rows of the list, with the removed devices before those of this console.
    function list() {
        const rows = [];
        let section = "";
        for (const entry of shell.myDevices) {
            if (entry.row === Shell.ConsoleNameRow)
                rows.push(...shell.removedDevices.map((removed, i) => ({
                            text: removed.name,
                            //: Beside the name of a device that was taken out: %1 lists the names of the devices, off since then, that do not know it yet.
                            value: qsTr("Accepted by %1 until next turned on").arg(removed.acceptedBy.join(", ")),
                            header: i === 0 ? qsTr("Removed") : "",
                            readOnly: true
                        })));
            const begins = header(entry.row);
            rows.push(Object.assign(listed(entry), {
                header: begins !== section ? begins : ""
            }));
            section = begins;
        }
        return rows;
    }

    function description(row) {
        switch (row) {
        case Shell.UnknownPlayerRow:
            return qsTr("Tell who this player is to share their saves.");
        case Shell.AddHomeDeviceRow:
            return qsTr("Shares games and saves between your consoles, over your own network.");
        case Shell.ConsoleNameRow:
            return qsTr("The name that your other devices show.");
        case Shell.ShowGamesRow:
            return qsTr("Your other devices can list the games of this console and ask for them.");
        case Shell.LeaveHomeRow:
            return qsTr("This console leaves your other devices, and keeps its games and saves.");
        default:
            return "";
        }
    }

    function actionLabel(action) {
        switch (action) {
        case Shell.NameHomeDevice:
            return {
                text: qsTr("Name"),
                value: device.name
            };
        case Shell.KeepHomeDevice:
            return {
                //: Says that a device that another one had added stays among those of the player.
                text: qsTr("Keep this device")
            };
        default:
            return {
                text: Strings.removeDevice
            };
        }
    }

    function answer(entry) {
        switch (entry.answer) {
        case Shell.SamePlayer:
            //: Who a player is: %1 is the name of a profile of the other consoles.
            return qsTr("The same as %1").arg(Strings.profileName(entry.profile));
        case Shell.AddPlayer:
            return playsOn === "" ? qsTr("Add this player to the other consoles") : qsTr("Add this player here");
        default:
            return playsOn === "" ? qsTr("Keep only here") :
                //: %1 is the name of a console.
                qsTr("Keep only on %1").arg(playsOn);
        }
    }

    RowsPage {
        anchors.fill: parent
        visible: root.inList
        metrics: root.metrics
        title: Strings.myDevices
        rows: root.list()
        focusIndex: root.inList ? root.focusedRow : -1
        showsFocus: root.showsFocus
        description: root.inList ? root.description(root.shell.myDevices[root.focusedRow]?.row) : ""
    }

    RowsPage {
        anchors.fill: parent
        visible: root.inDevice
        metrics: root.metrics
        title: root.device.name
        caption: Strings.homeDeviceFacts(root.device)
        rows: root.shell.homeDeviceRows.map(action => root.actionLabel(action))
        focusIndex: root.inDevice ? root.focusedRow : -1
        showsFocus: root.showsFocus
        description: root.device.undecided ? qsTr("The device that added it was removed. It receives no game and no save until you keep it.") : ""
    }

    RowsPage {
        anchors.fill: parent
        visible: root.inRemoval
        metrics: root.metrics
        title: Strings.removeDevice
        //: %1 is the name of the device to remove. The devices that it added follow, each with a switch.
        caption: qsTr("%1 had added these devices. Turn off those that don't stay.").arg(root.device.name)
        rows: [...root.shell.addedDevices.map(added => ({
                        icon: Strings.homeDeviceIcon(added.device),
                        text: added.device.name,
                        toggles: true,
                        on: added.stays
                    })),
            {
                //: %1 is the name of a device.
                text: qsTr("Remove %1").arg(root.device.name)
            }
        ]
        focusIndex: root.inRemoval ? root.focusedRow : -1
        showsFocus: root.showsFocus
    }

    RowsPage {
        anchors.fill: parent
        visible: root.inPlayer
        metrics: root.metrics
        //: %1 is the name of a player of another console, or of this one.
        title: qsTr("Who is %1?").arg(root.playerName)
        caption: root.playsOn === "" ? qsTr("Your other consoles don't know this player.") :
            //: %1 is the name of a console.
            qsTr("This player plays on %1.").arg(root.playsOn)
        rows: root.shell.playerAnswers.map(entry => ({
                    text: root.answer(entry)
                }))
        focusIndex: root.inPlayer ? root.focusedRow : -1
        showsFocus: root.showsFocus
        description: {
            switch (root.inPlayer ? root.shell.playerAnswers[root.focusedRow]?.answer : undefined) {
            case Shell.SamePlayer:
                return qsTr("Their saves and their play time are put together. No save is lost.");
            case Shell.AddPlayer:
                return root.playsOn === "" ? qsTr("The other consoles get this profile, with its saves.") : qsTr("This console gets this profile, with its saves.");
            case Shell.KeepPlayerApart:
                return qsTr("The saves of this player stay on their console.");
            default:
                return "";
            }
        }
    }
}

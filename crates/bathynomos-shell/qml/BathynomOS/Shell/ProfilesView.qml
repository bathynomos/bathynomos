pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// Profiles: the row of profiles, the page of one of them, or the pictures to
// choose from.
Item {
    id: root

    required property ShellController shell
    required property Metrics metrics
    // Whether the focused element is drawn focused.
    required property bool showsFocus
    // Whether the screen has the focus, and its edges answer.
    property bool active: false

    // Text entry starts with it for a player who chose none.
    readonly property string defaultName: Strings.defaultName
    // Whether the console asks who plays from now on, as it starts or wakes.
    readonly property bool atStart: shell.profilesPlace === Shell.AtStart
    readonly property bool overPicture: atStart && shell.themeOpacity(shell.themeIndex) > 0
    readonly property bool inPictures: shell.profilesPlace === Shell.AtProfilePicture || shell.profilesPlace === Shell.AtNewProfile
    readonly property string title: {
        if (shell.profilesPlace === Shell.AtProfilePage) {
            //: The page of one player of the console.
            return qsTr("Profile");
        }
        if (inPictures) {
            //: The title of the pictures that can stand for a player.
            return qsTr("Choose a picture");
        }
        if (atStart)
            return Strings.whoPlays;
        //: The players of the console.
        return qsTr("Profiles");
    }
    readonly property var hints: {
        const back = {
            button: HintBar.Back,
            label: qsTr("Back")
        };
        const choose = {
            button: HintBar.Accept,
            label: qsTr("Choose")
        };
        if (atStart)
            return [choose];
        const row = shell.profilesPlace === Shell.AtProfilePage ? shell.profileRows[shell.profileRowFocus] : undefined;
        if (row === Shell.ShowAchievementsRow || row === Shell.RecordActivityRow) {
            const on = row === Shell.ShowAchievementsRow ? shell.chosenProfile.showsAchievements : shell.chosenProfile.recordsActivity;
            return [back,
                {
                    button: HintBar.Accept,
                    label: on ? Strings.turnOff : Strings.turnOn
                }
            ];
        }
        if (shell.profilesPlace !== Shell.AtProfiles)
            return [back, choose];
        if (shell.profileFocus === shell.profiles.length)
            return [back,
                {
                    button: HintBar.Accept,
                    label: qsTr("Open")
                }
            ];
        return [back,
            {
                button: HintBar.Action,
                //: What a button does: opens the page of a profile, to change it.
                label: qsTr("Edit")
            },
            choose];
    }

    onDefaultNameChanged: shell.setDefaultName(defaultName)
    Component.onCompleted: shell.setDefaultName(defaultName)

    transform: Nudge {
        id: nudge

        metrics: root.metrics
    }

    // The interface of the focused profile, before it is chosen.
    ThemeFade {
        anchors.fill: parent
        shell: root.shell
        theme: root.atStart && root.visible ? root.shell.themeIndex : -1
    }

    ProfileTiles {
        id: tiles

        x: Math.round(overflows ? root.metrics.marginX : (root.width - width) / 2)
        y: Math.round((root.metrics.contentTop + root.metrics.contentBottom - fullHeight) / 2)
        shell: root.shell
        metrics: root.metrics
        available: root.width - 2 * root.metrics.marginX
        focusIndex: root.shell.profileFocus
        markedIndex: root.atStart ? -1 : root.shell.currentProfile
        large: root.atStart
        overPicture: root.overPicture
        takesTouch: root.atStart && root.active
        onTapped: (index, finger) => root.shell.touchTapped(finger, Shell.WhoPlaysProfiles, index)
        showsFocus: root.showsFocus
        addTile: root.shell.addProfileTile
        spinnerIndex: root.shell.profileSpinner
        visible: root.atStart || root.shell.profilesPlace === Shell.AtProfiles
    }

    ProfilePage {
        anchors.fill: parent
        shell: root.shell
        metrics: root.metrics
        showsFocus: root.showsFocus
        visible: root.shell.profilesPlace === Shell.AtProfilePage
    }

    AvatarGrid {
        anchors.fill: parent
        shell: root.shell
        metrics: root.metrics
        showsFocus: root.showsFocus
        visible: root.inPictures
    }

    Connections {
        target: root.shell
        enabled: root.active

        function onBoundaryReached(direction) {
            nudge.play(direction);
        }
    }
}

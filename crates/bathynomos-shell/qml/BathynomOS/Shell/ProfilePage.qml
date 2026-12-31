import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// A profile's page: its name and what can be changed, beside its avatar.
ProfileSheet {
    id: root

    required property ShellController shell
    // Whether the focused row is drawn focused.
    required property bool showsFocus

    function entry(row) {
        switch (row) {
        case Shell.ProfileNameRow:
            return {
                icon: "pencil-simple",
                //: What a player is called.
                text: qsTr("Name"),
                value: name,
                opensPage: true
            };
        case Shell.ProfilePictureRow:
            return {
                icon: "user",
                //: The picture that stands for a player.
                text: qsTr("Picture"),
                opensPage: true
            };
        case Shell.ShowAchievementsRow:
            return {
                icon: "eye",
                text: qsTr("Show achievements"),
                toggles: true,
                on: shell.chosenProfile.showsAchievements
            };
        case Shell.AllAchievementsRow:
            return {
                icon: "trophy",
                //: Opens the achievements of all the games of a profile.
                text: qsTr("All achievements"),
                value: shell.achievementsKnown ? Strings.number(shell.achievementCounts.unlocked) : "",
                opensPage: true
            };
        case Shell.SignInRow:
            return signIn();
        case Shell.SignOutRow:
            return {
                icon: "x",
                //: Leaves the account of the service that has the achievements.
                text: qsTr("Sign out"),
                value: shell.achievementsAccountRefused ? "" : shell.achievementsAccount
            };
        case Shell.RecordActivityRow:
            return {
                icon: "clock-counter-clockwise",
                //: A switch: whether what the player does is kept, day by day.
                text: qsTr("Keep my history"),
                toggles: true,
                on: shell.chosenProfile.recordsActivity
            };
        case Shell.EraseActivityRow:
            return {
                icon: "x",
                text: qsTr("Erase history")
            };
        default:
            return {
                icon: "trash",
                text: qsTr("Delete profile")
            };
        }
    }

    // The account of RetroAchievements, whose name is not translated.
    function signIn() {
        const row = {
            icon: "globe",
            opensPage: !shell.achievementsSigningIn,
            busy: shell.achievementsSigningIn
        };
        if (!shell.achievementsAccountRefused)
            return Object.assign(row, {
                //: Opens the entry of the name and the password of the service that has the achievements.
                text: qsTr("Sign in"),
                value: "RetroAchievements",
                //: %1 is the name of the service that has the achievements.
                note: qsTr("The achievements of your games come from %1, which learns this console's internet address, its version, and which games are in its library.").arg("RetroAchievements")
            });
        return Object.assign(row, {
            text: qsTr("Sign in again"),
            value: shell.achievementsAccount,
            //: %1 is the name of the service that has the achievements.
            note: qsTr("%1 asks you to sign in again. What you unlock until then is kept, and sent afterwards.").arg("RetroAchievements"),
            warns: true
        });
    }

    name: Strings.profileName(shell.chosenProfile)
    picture: shell.avatarSource(shell.chosenProfile.avatar)
    rows: shell.profileRows.map(entry)
    focusIndex: showsFocus ? shell.profileRowFocus : -1
}

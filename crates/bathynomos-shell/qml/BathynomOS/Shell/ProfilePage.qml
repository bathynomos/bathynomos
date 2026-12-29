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
        default:
            return {
                icon: "trash",
                text: qsTr("Delete profile")
            };
        }
    }

    name: Strings.profileName(shell.chosenProfile)
    picture: shell.avatarSource(shell.chosenProfile.avatar)
    rows: shell.profileRows.map(entry)
    focusIndex: showsFocus ? shell.profileRowFocus : -1
}

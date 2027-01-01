import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// Deleting the save of a game that is not on the console, over their list.
QuestionDialog {
    id: root

    readonly property var save: shell.askedSave
    readonly property bool namesProfile: shell.profiles.length > 1 && save.profile !== undefined

    shown: shell.homeDialog === Shell.DeleteSaveDialog
    focusIndex: shell.homeDialogFocus
    spacing: metrics.narrow ? metrics.space3 : metrics.space5
    confirmation: {
        if (shell.askedSaveIsShared)
            //: A button: deletes the save on this console; the other devices of the player keep it.
            return qsTr("Delete here");
        //: A button: deletes the save.
        return qsTr("Delete");
    }
    //: A button: deletes the save on this console and on the player's other devices.
    widerConfirmation: shell.askedSaveIsShared ? qsTr("Delete everywhere") : ""

    DialogHeader {
        width: parent.width
        metrics: root.metrics
        title: {
            if (!root.save.title)
                return qsTr("Delete the save of an unknown game?");
            //: %1 is the title of a game.
            return qsTr("Delete the save of %1?").arg(root.save.title);
        }
        subtitle: root.namesProfile ? Strings.profileName(root.save.profile) : ""
        subtitlePicture: Avatar {
            width: root.metrics.rowArt
            metrics: root.metrics
            picture: root.namesProfile ? root.shell.avatarSource(root.save.profile.avatar) : ""
        }
    }

    UiText {
        // The buttons tell what stays where.
        visible: !root.shell.askedSaveIsShared
        width: parent.width
        metrics: root.metrics
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        text: qsTr("It can't be recovered.")
    }
}

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// The rows of a profile's page about the account that its achievements come with.
QtObject {
    // The name of the account; empty while the profile has none.
    required property string account
    // Whether the service no longer takes the account as it signed in.
    required property bool refused
    // Not translated: the name of the service.
    readonly property string service: "RetroAchievements"
    readonly property var signOut: ({
            icon: "x",
            //: Leaves the account of the service that has the achievements.
            text: qsTr("Sign out"),
            value: refused ? "" : account
        })
    // As a ProfileSheet takes them.
    readonly property var rows: {
        if (account === "")
            return [
                {
                    header: Strings.achievements,
                    icon: "trophy",
                    //: Opens the entry of the name and the password of the service that has the achievements.
                    text: qsTr("Sign in"),
                    value: service,
                    opensPage: true,
                    //: %1 is the name of the service that has the achievements.
                    note: qsTr("The achievements of your games come from %1, which learns this console's internet address, its version, and which games are in its library.").arg(service)
                }
            ];
        if (!refused)
            return [Object.assign({
                    header: Strings.achievements
                }, signOut)];
        return [
            {
                header: Strings.achievements,
                icon: "trophy",
                text: qsTr("Sign in again"),
                value: account,
                opensPage: true,
                //: %1 is the name of the service that has the achievements.
                note: qsTr("%1 asks you to sign in again. What you unlock until then is kept, and sent afterwards.").arg(service),
                warns: true
            },
            signOut
        ];
    }
}

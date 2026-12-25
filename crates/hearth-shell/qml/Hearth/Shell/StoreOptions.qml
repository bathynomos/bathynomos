import QtQuick
import Hearth.Design
import Hearth.Shell

// What can be done with a store, in a panel from the left over its page or its row on "Add".
OptionsPanel {
    id: root

    entries: shell.storeOptions
    focusIndex: shell.storeOptionFocus
    icon: entry => entry === Shell.RemoveStore ? "trash" : "user"
    label: entry => {
        if (entry === Shell.RemoveStore)
            //: Removes a store, such as GOG, from the console.
            return qsTr("Remove store");
        //: Of the player's account at a store.
        return qsTr("Sign out");
    }

    header: PanelHeader {
        width: parent.width
        metrics: root.metrics
        name: root.shell.storeOptionsName
        captions: root.shell.storeOptionsPlayer ? [root.shell.storeOptionsPlayer] : []
    }
}

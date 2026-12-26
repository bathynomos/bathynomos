import QtQuick
import Hearth.Design
import Hearth.Shell

// How to prepare a computer for its games to be played here. With the page that
// pairs, the only one that names the program it needs.
StageTemplate {
    id: root

    title: qsTr("Prepare the computer")
    body: qsTr("Do this once, at the computer.")

    NumberedSteps {
        anchors.verticalCenter: parent.verticalCenter
        width: parent.width
        metrics: root.metrics
        steps: [
            //: Sunshine is the name of a program, and app.lizardbyte.dev the address of its site.
            qsTr("Install Sunshine, a free program, from app.lizardbyte.dev."),
            //: ViGEmBus is the name of a program.
            qsTr("On Windows, install ViGEmBus too: games need it to see your controllers."),
            qsTr("Open Sunshine at https://localhost:47990 in a browser and choose a name and a password for it. The browser warns about this page: continue to it."),
            qsTr("Leave the computer on, and come back to the console.")]
    }
}

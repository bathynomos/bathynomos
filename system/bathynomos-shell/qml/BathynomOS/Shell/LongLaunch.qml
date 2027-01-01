import QtQuick
import BathynomOS.Design

// Under the cover of a game that starts: that it takes longer than usual.
UiText {
    id: root

    required property bool shown

    // Over the black of the launch.
    color: Tokens.darkPalette.textSecondary
    elide: Text.ElideRight
    //: Under the cover of a game that is starting.
    text: qsTr("Taking longer than usual")
    visible: opacity > 0
    opacity: shown ? 1 : 0

    Behavior on opacity {
        NumberAnimation {
            duration: Tokens.durationBase
        }
    }
}

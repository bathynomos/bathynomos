import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// The ball of the logo alone, over any picture. Its eye shuts as the console goes
// to sleep, and opens as it wakes; the picture then shows again.
Rectangle {
    id: root

    required property Metrics metrics
    required property int phase
    // How far the eye is shut, from 0 to 1.
    property real shut: 0

    // Dark whatever the theme, as the screen before and after it.
    color: Tokens.darkPalette.bgBase
    opacity: 0
    visible: opacity > 0

    states: [
        State {
            name: "shuts"
            when: root.phase === Shell.EyeShuts

            PropertyChanges {
                root.opacity: 1
                root.shut: 1
            }
        },
        // Without a transition: the console may be suspended at once, and shows
        // nothing else as it wakes.
        State {
            name: "shut"
            when: root.phase === Shell.EyeShut

            PropertyChanges {
                root.opacity: 1
                root.shut: 1
            }
        },
        State {
            name: "opens"
            when: root.phase === Shell.EyeOpens

            PropertyChanges {
                root.opacity: 1
                root.shut: 0
            }
        }
    ]

    // They end within the time that the shell leaves to the eye.
    transitions: [
        Transition {
            to: "shuts"

            Fade {}
            Wink {}
        },
        Transition {
            to: "opens"

            Fade {}
            Wink {}
        },
        Transition {
            to: ""

            Fade {}
        }
    ]

    component Fade: NumberAnimation {
        property: "opacity"
        duration: Tokens.durationSlow
        easing.type: Tokens.easingMove
    }

    component Wink: SequentialAnimation {
        PauseAnimation {
            duration: Tokens.durationFast
        }
        NumberAnimation {
            property: "shut"
            duration: Tokens.durationSlow
            easing.type: Tokens.easingMove
        }
    }

    LogoBall {
        anchors.centerIn: parent
        diameter: root.metrics.bootBallSize
        color: Tokens.darkPalette.textPrimary
        shut: root.shut
    }
}

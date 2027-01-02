import QtQuick
import QtQuick.Window
import BathynomOS.Design
import BathynomOS.Media

// The only window.
Window {
    id: root

    required property MediaSpace space

    // The keys stand for the buttons of a controller.
    function button(key: int): int {
        switch (key) {
        case Qt.Key_Up:
            return MediaSpace.UpButton;
        case Qt.Key_Down:
            return MediaSpace.DownButton;
        case Qt.Key_Left:
            return MediaSpace.LeftButton;
        case Qt.Key_Right:
            return MediaSpace.RightButton;
        case Qt.Key_Return:
        case Qt.Key_Enter:
            return MediaSpace.ConfirmButton;
        case Qt.Key_Escape:
        case Qt.Key_Back:
            return MediaSpace.BackButton;
        case Qt.Key_Menu:
        case Qt.Key_Tab:
            return MediaSpace.MenuButton;
        case Qt.Key_PageUp:
            return MediaSpace.PreviousButton;
        case Qt.Key_PageDown:
            return MediaSpace.NextButton;
        case Qt.Key_Space:
            return MediaSpace.ActionButton;
        case Qt.Key_Minus:
            return MediaSpace.SmallerButton;
        case Qt.Key_Plus:
        case Qt.Key_Equal:
            return MediaSpace.LargerButton;
        default:
            return -1;
        }
    }

    function hear(event: var, pressed: bool): void {
        const typed = space.shown === MediaSpace.SearchShows;
        const button = root.button(event.key);
        event.accepted = typed || button >= 0;
        if (!event.accepted || event.isAutoRepeat)
            return;
        if (typed)
            space.typeKey(event.key, event.text, pressed);
        // What went down before the player typed comes up then.
        if (button >= 0 && !(typed && pressed))
            space.key(button, pressed);
    }

    width: Screen.width
    height: Screen.height
    visible: true
    color: Tokens.bgBase
    title: "BathynomOS"

    // The image of the console has it among its fonts.
    FontLoader {
        source: "../assets/manrope/Manrope.ttf"
    }

    MediaView {
        anchors.fill: parent
        space: root.space
        metrics: Metrics {
            readonly property bool upright: viewHeight > viewWidth

            viewWidth: root.width
            viewHeight: root.height
            panelHeight: 0
            uiScale: 1
            // Upright, as a phone that one holds, its width makes the sizes.
            unit: upright ? Math.max(0.47, viewWidth / 1333) : viewHeight / 1080
        }
        focus: true
        Keys.onPressed: event => root.hear(event, true)
        Keys.onReleased: event => root.hear(event, false)
    }

    Connections {
        target: root.space

        function onLeft() {
            Qt.quit();
        }
    }
}

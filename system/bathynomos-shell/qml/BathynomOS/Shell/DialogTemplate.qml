import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// A dialog of the shell, which answers the controller.
DialogLayer {
    id: root

    required property ShellController shell

    buttonLabels: shell.hintLabels
    confirmsRight: shell.hintsConfirmRight
    onBackTapped: finger => shell.touchBack(finger)

    property Connections boundary: Connections {
        target: root.shell
        enabled: root.shown && root.active

        function onBoundaryReached(direction) {
            root.nudge(direction);
        }
    }
}

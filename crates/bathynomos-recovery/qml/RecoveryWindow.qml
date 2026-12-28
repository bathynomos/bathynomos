import QtQuick
import BathynomOS.Design
import BathynomOS.Recovery

// The window of an output: the failure screen on the primary one, and the boot
// scene on the others, as on every output once the console restarts or powers
// off.
Rectangle {
    id: root

    required property RecoveryController controller
    required property bool primary

    color: Tokens.bgBase

    Metrics {
        id: metrics

        viewWidth: root.width
        viewHeight: root.height
        panelHeight: Panels.height(Screen.name, root.controller.builtInPanels)
        uiScale: 1
    }

    FailureScreen {
        anchors.fill: parent
        visible: root.primary && bootScene.opacity < 1
        controller: root.controller
        metrics: metrics
    }

    BootScene {
        id: bootScene

        anchors.fill: parent
        metrics: metrics
        leaving: root.controller.shuttingDown
        still: true
        showing: root.controller.shuttingDown || !root.primary
        // Over a game, the first picture is the boot scene itself.
        fades: root.controller.shown
    }

    Connections {
        target: root.controller

        function onElementPressed() {
            Motion.pressed();
        }
    }
}

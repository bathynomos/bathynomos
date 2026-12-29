import QtQuick
import BathynomOS.Design
import BathynomOS.SelfTest

// The window of an output: the tests on the primary one, and the boot scene on
// the others, as on every output before the shell takes over.
Rectangle {
    id: root

    required property SelfTestController controller
    required property bool primary

    color: Tokens.bgBase

    Metrics {
        id: metrics

        viewWidth: root.width
        viewHeight: root.height
        panelHeight: Panels.height(Screen.name, root.controller.builtInPanels)
        uiScale: 1
    }

    TestScreen {
        anchors.fill: parent
        visible: root.primary && bootScene.cover < 1
        controller: root.controller
        metrics: metrics
    }

    BootScene {
        id: bootScene

        anchors.fill: parent
        metrics: metrics
        still: true
        showing: root.controller.screen === SelfTest.Leaving || !root.primary
        fades: true
    }

    Connections {
        target: root.controller

        function onElementPressed() {
            Motion.pressed();
        }
    }
}

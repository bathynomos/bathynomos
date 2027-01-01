import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

Item {
    id: root

    property int failures: 0
    property int step: 0

    // Each phase, what holds at once, then what holds once it has moved.
    readonly property var steps: [
        {
            phase: Shell.EyeShuts,
            atOnce: () => eye.opacity < 1 && eye.shut === 0,
            then: () => eye.opacity === 1 && eye.shut === 1
        },
        {
            phase: Shell.EyeShut,
            atOnce: () => eye.opacity === 1 && eye.shut === 1,
            then: () => eye.opacity === 1 && eye.shut === 1
        },
        {
            phase: Shell.EyeOpens,
            atOnce: () => eye.opacity === 1 && eye.shut === 1,
            then: () => eye.opacity === 1 && eye.shut === 0
        },
        {
            phase: Shell.EyeAway,
            atOnce: () => eye.visible,
            then: () => !eye.visible
        },
        {
            // Asleep behind dark displays: nothing of the picture is left.
            phase: Shell.EyeShut,
            atOnce: () => eye.opacity === 1 && eye.shut === 1,
            then: () => eye.opacity === 1 && eye.shut === 1
        }
    ]

    function check(holds: bool, when: string) {
        if (!holds) {
            console.error("failed: step", step, when, "opacity", eye.opacity, "shut", eye.shut);
            failures += 1;
        }
    }

    function next() {
        if (step === steps.length)
            return Qt.exit(failures);
        eye.phase = steps[step].phase;
        check(steps[step].atOnce(), "at once");
        settle.start();
    }

    Component.onCompleted: next()

    Metrics {
        id: metrics

        viewWidth: 1920
        viewHeight: 1080
        panelHeight: 0
        uiScale: 1
    }

    SleepEye {
        id: eye

        phase: Shell.EyeAway
        metrics: metrics
    }

    Timer {
        id: settle

        interval: 1000
        onTriggered: {
            root.check(root.steps[root.step].then(), "settled");
            root.step += 1;
            root.next();
        }
    }
}

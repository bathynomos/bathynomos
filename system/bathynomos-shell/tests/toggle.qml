import QtQuick
import BathynomOS.Design

Item {
    id: root

    Component.onCompleted: {
        let failures = 0;
        for (const toggle of [off, on]) {
            const knob = toggle.children[0];
            const above = knob.y;
            const below = toggle.height - knob.y - knob.height;
            const beside = toggle.on ? toggle.width - knob.x - knob.width : knob.x;
            if (Math.abs(above - below) > 0.01 || Math.abs(above - beside) > 0.01) {
                console.error("failed: above", above, "below", below, "beside", beside);
                failures += 1;
            }
        }
        Qt.exit(failures);
    }

    // Those of a phone, whose lengths are not whole.
    Metrics {
        id: sizes

        viewWidth: 412
        viewHeight: 924
        panelHeight: 0
        uiScale: 0.55
    }

    Toggle {
        id: off

        metrics: sizes
        on: false
    }

    Toggle {
        id: on

        metrics: sizes
        on: true
    }
}

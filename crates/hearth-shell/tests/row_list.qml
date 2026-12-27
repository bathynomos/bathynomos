import QtQuick
import Hearth.Design

Item {
    id: root

    property int failures: 0
    property int step: 0
    property int count: 30

    // What is done, then the scroll it leads to.
    readonly property var steps: [
        {
            act: () => list.focusIndex = 29,
            scroll: 2700
        },
        {
            // The last stop leaves room under the last row.
            act: () => list.height = 350,
            scroll: 2700
        },
        {
            act: () => {
                list.height = 1050;
                list.focusIndex = 28;
            },
            scroll: 2000
        },
        {
            act: () => {
                root.count = 12;
                list.focusIndex = -1;
            },
            scroll: 200
        },
        {
            act: () => root.count = 4,
            scroll: 0
        },
        {
            act: () => root.count = 0,
            scroll: 0
        }
    ]

    function next() {
        if (step === steps.length)
            return Qt.exit(failures);
        steps[step].act();
        settle.start();
    }

    Component.onCompleted: {
        Motion.reduced = true;
        next();
    }

    RowList {
        id: list

        width: 100
        height: 300
        focusIndex: 0
        metrics: Metrics {
            viewHeight: 1080
            uiScale: 1
        }

        Repeater {
            model: root.count

            delegate: Item {
                required property int index

                y: list.places[index]?.top ?? 0
                width: 100
                height: 100
            }
        }
    }

    // The list follows a change of its rows at the next turn.
    Timer {
        id: settle

        interval: 20
        onTriggered: {
            const row = list.items[0];
            const at = row ? row.mapToItem(list, 0, 0).y : 0;
            if (list.scroll !== root.steps[root.step].scroll || at !== -list.scroll) {
                console.error("failed: step", root.step, "scroll", list.scroll, "first row at", at);
                root.failures += 1;
            }
            root.step += 1;
            root.next();
        }
    }
}

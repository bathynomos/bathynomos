import QtQuick
import BathynomOS.Design

Item {
    id: root

    property int failures: 0
    property int step: 0
    property int count: 30

    // What is done, then the scroll it leads to.
    readonly property var steps: [
        {
            // The rows before the first one that takes the focus show with it.
            act: () => {
                list.firstFocus = 2;
                list.focusIndex = 2;
            },
            scroll: 0
        },
        {
            act: () => {
                list.firstFocus = 0;
                list.focusIndex = 29;
            },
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
            act: () => root.count = 0,
            scroll: 0
        },
        {
            act: () => {
                root.count = 30;
                Motion.reduced = false;
                Qt.callLater(() => list.focusIndex = 29);
                leaves.start();
            },
            scroll: 2000
        }
    ]

    function next() {
        if (step === steps.length)
            return Qt.exit(failures);
        steps[step].act();
        settle.start();
    }

    Component.onCompleted: {
        made.height = 1000;
        Motion.reduced = true;
        next();
    }

    RowList {
        id: list

        width: 100
        height: 300
        focusIndex: 0
        metrics: Metrics {
            viewWidth: 1920
            viewHeight: 1080
            panelHeight: 0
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

    // Its height follows once its rows are there, as on a page that opens.
    RowList {
        id: made

        width: 100
        height: 0
        focusIndex: 3
        metrics: list.metrics

        Repeater {
            model: 30

            delegate: Item {
                width: 100
                height: 100
            }
        }
    }

    // Before the list is where its focus took it.
    Timer {
        id: leaves

        interval: 100
        onTriggered: {
            if (list.scroll === list.target) {
                console.error("failed: the list is there before its focus leaves");
                root.failures += 1;
            }
            list.focusIndex = -1;
        }
    }

    // The list follows a change of its rows at the next turn, and longer when it moves.
    Timer {
        id: settle

        interval: Motion.reduced ? 20 : 2000
        onTriggered: {
            if (made.scroll !== 0) {
                console.error("failed: a list scrolled for a height that it had as it was made");
                root.failures += 1;
            }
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

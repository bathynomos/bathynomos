import QtQuick
import BathynomOS.Design

Item {
    id: root

    property int seen: 0
    property int lost: 0
    // Long to go through from one object to the next: a collection in steps
    // is not over when the page that it started in is made.
    property var ballast: null

    // A row within another has no parent yet while its own content is made.
    component Crowded: RowFrame {
        metrics: sizes

        Item {
            // As the row is made, garbage enough for most collections to start here.
            onParentChanged: {
                let garbage = null;
                for (let index = 0; index < 1000; ++index)
                    garbage = {
                        index: index
                    };
            }
        }
    }

    Component.onCompleted: {
        let chain = null;
        for (let index = 0; index < 1000000; ++index)
            chain = {
                next: chain
            };
        ballast = chain;
        make.start();
    }

    Metrics {
        id: sizes

        viewWidth: 1280
        viewHeight: 720
        panelHeight: 0
        uiScale: 1
    }

    Component {
        id: page

        Loader {
            sourceComponent: Item {
                Crowded {}
            }
        }
    }

    Item {
        id: pages
    }

    // Each page is looked at once the collection that it was made in is over.
    Timer {
        id: make

        interval: 1
        repeat: true
        onTriggered: {
            if (page.createObject(pages)?.item?.children.length !== 1) {
                console.error("failed: a page was not made");
                Qt.exit(-1);
                return;
            }
            if (pages.children.length <= 100)
                return;
            const oldest = pages.children[0];
            const row = oldest.item.children[0];
            if (row.transform[0].target !== row)
                root.lost += 1;
            oldest.parent = null;
            oldest.destroy();
            root.seen += 1;
            if (root.seen === 4000) {
                if (root.lost > 0)
                    console.error("failed: rows that lost their properties:", root.lost);
                Qt.exit(root.lost);
            }
        }
    }
}

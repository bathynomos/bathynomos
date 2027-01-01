import QtQuick
import BathynomOS.Design
import BathynomOS.Media
import BathynomOS.Shell
import Gallery

// T10 Browse, as the page of a medium.
Screen {
    id: root

    title: metrics.narrow ? "" : "Multimedia"
    tabs: ["Films", "Series", "Music", "Podcasts", "Books, comics"]
    tab: 4
    hints: [
        {
            button: HintBar.Back,
            label: "Back"
        },
        {
            button: HintBar.Accept,
            label: "Continue"
        }
    ]

    MediumPage {
        anchors.fill: parent
        metrics: root.metrics
        focusSection: 0
        focusIndex: 0
        sections: [
            {
                heading: "Continue",
                kind: SectionList.Tiles,
                entries: Prints.some(0, 3).map(print => Object.assign({
                        shape: 0.71,
                        share: 0.4
                    }, print))
            },
            {
                heading: "All the books and comics",
                kind: SectionList.Grid,
                shape: 0.71,
                entries: Prints.some(3, 9)
            }
        ]
    }
}

import QtQuick
import BathynomOS.Design
import BathynomOS.Media
import BathynomOS.Shell
import Gallery

// T11 Item, as the page of an album.
Item {
    id: root

    required property Metrics metrics
    required property ShellController shell
    readonly property var album: Prints.some(8, 1)[0]

    TitlePage {
        anchors.fill: parent
        metrics: root.metrics
        name: root.album.name
        facts: "Ada Morel · 2014 · 4 songs · 14 min"
        cover: root.album.cover
        action: "Listen"
        icon: "play"
        others: [
            {
                icon: "star",
                text: "My list"
            },
            {
                icon: "dots-three",
                text: "More"
            }
        ]
        focusSection: -1
        focusIndex: 0
        sections: [
            {
                kind: SectionList.Entries,
                entries: [["Prelude", "3:34"], ["Setting Out", "4:02"], ["Under the Rain", "3:12"], ["Mirages", "3:20"]].map(([name, length], place) => ({
                            name: `${place + 1}   ${name}`,
                            value: length
                        }))
            }
        ]
    }

    HintBar {
        anchors.right: parent.right
        anchors.rightMargin: root.metrics.marginX
        metrics: root.metrics
        buttonLabels: root.shell.hintLabels
        confirmsRight: root.shell.hintsConfirmRight
        hints: [
            {
                button: HintBar.Back,
                label: "Back"
            },
            {
                button: HintBar.Accept,
                label: "Listen"
            }
        ]
    }
}

import QtQuick
import BathynomOS.Design
import BathynomOS.Media
import BathynomOS.Shell
import Gallery

// T10 Browse, as the home of multimedia.
Item {
    id: root

    required property Metrics metrics
    required property ShellController shell
    readonly property list<var> started: [[0, 0.71, 0.6, "Chapter 4 · 12 min left"], [3, 1, 0.3, ""], [5, 0.71, 0, ""], [7, 1, 0.8, ""]].map(([print, shape, share, facts]) => Object.assign({
            shape: shape,
            share: share,
            facts: facts
        }, Prints.some(print, 1)[0]))

    HomePage {
        anchors.fill: parent
        metrics: root.metrics
        started: root.started
        fresh: [...Prints.some(8, 4),
            {
                name: "The Glass Orchard",
                shape: 0.71
            }
        ]
        media: [["Films", "film-strip"], ["Series", "monitor-play"], ["Music", "music-notes"], ["Podcasts", "microphone"], ["Books, comics", "book-open"]].map(([name, icon], place) => ({
                    name: name,
                    icon: icon,
                    covers: Prints.some(2 * place, 3).map(print => print.cover)
                }))
        focusLine: HomePage.Started
        focusIndex: 0
    }

    StatusBar {
        metrics: root.metrics
        shell: root.shell
    }

    HintBar {
        anchors.right: parent.right
        anchors.rightMargin: root.metrics.marginX
        metrics: root.metrics
        buttonLabels: root.shell.hintLabels
        confirmsRight: root.shell.hintsConfirmRight
        hints: [
            {
                button: HintBar.Menu,
                label: "Options"
            },
            {
                button: HintBar.Accept,
                label: "Continue"
            }
        ]
    }
}

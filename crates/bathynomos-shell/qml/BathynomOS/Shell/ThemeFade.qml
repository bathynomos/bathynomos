pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// The picture of a theme, which fades in once it is read, over that of the one
// before, which fades out. Only those that show are kept.
Item {
    id: root

    required property ShellController shell
    // By its place in `ShellController.themes`; -1 for none.
    required property int theme

    Repeater {
        model: root.shell.themes.length

        delegate: Loader {
            id: side

            required property int index
            readonly property bool chosen: index === root.theme

            anchors.fill: parent
            active: chosen || opacity > 0
            opacity: chosen && status === Loader.Ready && !(item as Backdrop).loading ? 1 : 0

            Behavior on opacity {
                NumberAnimation {
                    duration: Tokens.durationBase
                }
            }

            sourceComponent: Backdrop {
                shell: root.shell
                theme: side.index
            }
        }
    }
}

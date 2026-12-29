import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// A dialog that asks before it acts: what the caller puts in it, then Cancel,
// focused when it opens, and the button that acts.
DialogTemplate {
    id: root

    // 0 for Cancel, 1 for the button that acts, 2 for the one that does more.
    required property int focusIndex
    // The label of the button that acts.
    required property string confirmation
    // The label of a third button, which does the same to more; empty for none.
    property string widerConfirmation: ""
    readonly property list<string> labels: [Strings.cancel, confirmation, widerConfirmation].filter(label => label !== "")
    default property alias question: body.data

    hints: {
        const back = {
            button: HintBar.Back,
            label: Strings.cancel
        };
        // A on Cancel reads the same as B.
        return focusIndex === 0 ? [back] : [back,
            {
                button: HintBar.Accept,
                label: labels[focusIndex] ?? ""
            }
        ];
    }

    Column {
        id: body

        width: parent.width
        spacing: root.spacing
    }

    DialogButtons {
        width: parent.width
        metrics: root.metrics
        labels: root.labels
        stacked: root.labels.length > 2
        focusIndex: root.active ? root.focusIndex : -1
        takesTouch: root.takesTouch && root.active
        onTapped: (index, finger) => root.shell.touchTapped(finger, Shell.DialogButtons, index)
    }
}

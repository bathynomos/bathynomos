import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// T8 Text entry: asks for one line of text, with the on-screen keyboard.
// Specification: docs/design/keyboard.md.
Item {
    id: root

    required property ShellController shell
    required property Metrics metrics
    // Whether no layer is over text entry.
    required property bool active
    readonly property TextEntryView entry: shell.textEntry

    visible: entry.open

    StatusBar {
        metrics: root.metrics
        shell: root.shell

        UiText {
            width: Math.min(implicitWidth, root.width - 2 * root.metrics.marginX)
            metrics: root.metrics
            textStyle: UiText.Title
            elide: Text.ElideRight
            text: field.title
        }
    }

    EntryField {
        id: field

        x: Math.round(root.metrics.narrow ? keyboard.x + keyboard.width - width : (root.width - width) / 2)
        y: Math.round((root.metrics.contentTop + keyboard.y - height) / 2)
        // The Cancel button fits beside the field, which stays in place
        // when the button comes and goes; a narrow screen gives the field that
        // room until a finger needs the button.
        readonly property real cancelRoom: cancel.width + root.metrics.space4
        readonly property real sideRoom: !root.metrics.narrow ? 2 * cancelRoom : root.entry.touch ? cancelRoom : 0

        width: Math.round(Math.min(root.metrics.textFieldWidth, keyboard.width - sideRoom))
        metrics: root.metrics
        entry: root.entry
        onCaretRequested: position => root.shell.placeTextCaret(position)
        title: Strings.entryTitle(root.shell.textSubject, root.shell.joinedNetwork)
    }

    UiText {
        id: missing

        // Under the field, or on the line of the hints of a narrow screen, whose
        // keyboard is right under the field.
        x: root.metrics.narrow ? root.metrics.marginX : field.x + (field.width - width) / 2
        y: root.metrics.narrow ? root.height - root.metrics.marginBottom - (root.metrics.glyphSize + height) / 2 : field.y + field.height + root.metrics.space3
        visible: !root.entry.ready
        metrics: root.metrics
        textStyle: UiText.Label
        color: Tokens.textSecondary
        text: root.entry.empty && !root.entry.password ? Strings.enterName : Strings.atLeast(root.entry.minimum)
    }

    PillButton {
        id: cancel

        visible: root.entry.touch
        anchors.left: keyboard.left
        anchors.leftMargin: keyboard.inset
        anchors.verticalCenter: field.verticalCenter
        metrics: root.metrics
        text: Strings.cancel

        Accessible.role: Accessible.Button
        Accessible.name: text

        MultiPointTouchArea {
            anchors.fill: parent
            mouseEnabled: false
            onPressed: root.shell.cancelText()
        }
    }

    Keyboard {
        id: keyboard

        anchors.horizontalCenter: parent.horizontalCenter
        y: Math.round(root.metrics.contentBottom) - height
        width: Math.round(Math.min(root.metrics.keyboardMaxWidth, root.width - 2 * root.metrics.marginX))
        height: Math.round(Math.min(root.metrics.keyboardMaxHeight, root.metrics.contentBottom - root.metrics.contentTop - root.metrics.textFieldZone))
        metrics: root.metrics
        entry: root.entry
        active: root.active
        buttonLabels: root.shell.hintLabels
        word: Strings.keyWord
        spokenName: Strings.keyName
        onTouched: (finger, phase, x, y) => root.shell.touchKeyboard(finger, phase, x, y)
    }

    HintBar {
        visible: root.active && !root.entry.touch
        anchors.right: parent.right
        anchors.rightMargin: root.metrics.marginX
        metrics: root.metrics
        buttonLabels: root.shell.hintLabels
        confirmsRight: root.shell.hintsConfirmRight
        hints: {
            const variantsOpen = root.entry.variants.length > 0;
            const back = {
                button: HintBar.Back,
                label: variantsOpen ? qsTr("Back") : Strings.cancel
            };
            const accents = {
                button: HintBar.Accept,
                label: Strings.holdForAccents
            };
            if (root.shell.hintLabels === Controller.Keyboard) {
                const done = {
                    button: HintBar.Accept,
                    label: Strings.keyWord(TextEntryView.DoneKey)
                };
                return root.entry.ready ? [back, done] : [back];
            }
            // What the text misses takes the room of the accents on this line.
            const crowded = root.metrics.narrow && missing.visible;
            // Cancel keeps its place as the other one comes and goes.
            return root.entry.focusHasForms && !variantsOpen && !crowded ? [accents, back] : [back];
        }
    }

    Connections {
        target: root.shell
        enabled: root.entry.open && root.active

        function onBoundaryReached(direction) {
            if (direction === Controller.InPlace)
                field.nudge();
            else
                keyboard.nudge(direction);
        }
    }
}

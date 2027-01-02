import QtQuick
import BathynomOS.Design
import BathynomOS.Media

// T8 Text entry. Asks which podcast to add: the field, and the keyboard of the screen under
// it. The program has its hints under it.
Item {
    id: root

    required property MediaSpace space
    required property Metrics metrics

    readonly property TextEntryView entry: space.textEntry
    // What the buttons do. The accents of a letter close first.
    readonly property string accept: entry.focusHasForms && !space.searching ? qsTr("Hold for accents") : ""
    readonly property string back: entry.variants.length > 0 ? qsTr("Back") : qsTr("Cancel")

    UiText {
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottom: field.top
        anchors.bottomMargin: root.metrics.space4
        width: Math.min(implicitWidth, keyboard.width)
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.Wrap
        metrics: root.metrics
        textStyle: UiText.Title
        text: field.title
    }

    EntryField {
        id: field

        anchors.horizontalCenter: parent.horizontalCenter
        y: Math.round((keyboard.y - height) / 2)
        width: Math.round(Math.min(root.metrics.textFieldWidth, keyboard.width))
        metrics: root.metrics
        entry: root.entry
        title: qsTr("Which podcast do you want to add?")
        onCaretRequested: position => root.space.placeCaret(position)
    }

    Row {
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.top: field.bottom
        anchors.topMargin: root.metrics.space3
        spacing: root.metrics.iconGap

        Spinner {
            anchors.verticalCenter: parent.verticalCenter
            visible: root.space.searching
            metrics: root.metrics
        }

        UiText {
            readonly property bool failed: root.space.searchTrouble !== MediaSpace.NoTrouble

            width: Math.min(implicitWidth, keyboard.width)
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            metrics: root.metrics
            textStyle: UiText.Label
            color: failed && !root.space.searching ? Tokens.textPrimary : Tokens.textSecondary
            text: {
                if (root.space.searching)
                    return qsTr("Searching…");
                switch (root.space.searchTrouble) {
                case MediaSpace.NoTrouble:
                    return qsTr("Its name, or the address of its feed.");
                case MediaSpace.NoPodcast:
                    return qsTr("No podcast was found. Check its name, or type the address of its feed.");
                case MediaSpace.Unreachable:
                    return qsTr("Nothing answers. Check the connection to the internet.");
                default:
                    return qsTr("The search did not work. Try again later.");
                }
            }
        }
    }

    Keyboard {
        id: keyboard

        anchors.horizontalCenter: parent.horizontalCenter
        y: Math.round(root.metrics.contentBottom) - height
        width: Math.round(Math.min(root.metrics.keyboardMaxWidth, root.width - 2 * root.metrics.marginX))
        height: Math.round(Math.min(root.metrics.keyboardMaxHeight, root.metrics.contentBottom - root.metrics.contentTop - root.metrics.textFieldZone))
        opacity: root.space.searching ? 0.4 : 1
        metrics: root.metrics
        entry: root.entry
        active: !root.space.searching
        buttonLabels: root.space.buttonLabels
        word: KeyWords.word
        spokenName: KeyWords.spokenName
        onTouched: (finger, phase, x, y) => root.space.touchKeyboard(finger, phase, x, y)

        Behavior on opacity {
            NumberAnimation {
                duration: Tokens.durationBase
            }
        }
    }

    Connections {
        target: root.space
        enabled: root.visible

        function onNudged(direction) {
            if (direction === Controller.InPlace)
                field.nudge();
            else
                keyboard.nudge(direction);
        }
    }
}

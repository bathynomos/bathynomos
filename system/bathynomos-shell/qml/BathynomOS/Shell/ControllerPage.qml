pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// The page of a connected controller, or of a device paired over Bluetooth.
Item {
    id: root

    required property Metrics metrics
    required property string title
    // Shell.ControllerPageRow values.
    required property list<int> rows
    // The value of the focused one; -1 for none.
    required property int focusedRow
    // Whether it is drawn focused.
    required property bool showsFocus
    // The shell's `focusedController`.
    required property var controller
    // Why the buttons can't be tested; empty when they can.
    required property string testBlocker
    readonly property bool onLetters: focusedRow === Shell.ButtonLettersRow
    readonly property string focusName: rowName(focusedRow)
    readonly property string focusText: onLetters ? qsTr("Choose the picture that looks like your controller. It's kept for every controller of this model.") : ""

    function rowName(row: int): string {
        switch (row) {
        case Shell.ForgetDeviceRow:
            return qsTr("Forget this device");
        case Shell.ButtonLettersRow:
            //: What is printed on the buttons of a controller: A, B, X and Y, or other signs.
            return qsTr("Button letters");
        default:
            return Strings.testButtons;
        }
    }

    function rowValue(row: int): string {
        switch (row) {
        case Shell.TestButtonsRow:
            return testBlocker;
        case Shell.ButtonLettersRow:
            return Strings.buttonLetters(controller.chosenLabels ?? Controller.Position);
        default:
            return "";
        }
    }

    UiText {
        x: root.metrics.rowPadding
        width: parent.width - 2 * x
        metrics: root.metrics
        textStyle: UiText.Heading
        elide: Text.ElideRight
        text: root.title
    }

    Column {
        y: root.metrics.headingLine + root.metrics.space4
        width: parent.width

        Repeater {
            model: root.rows

            delegate: MenuRow {
                required property int modelData
                readonly property bool tests: modelData === Shell.TestButtonsRow

                width: parent.width
                metrics: root.metrics
                text: root.rowName(modelData)
                value: root.rowValue(modelData)
                held: tests && value !== ""
                opensPage: tests
                focused: root.showsFocus && modelData === root.focusedRow
            }
        }
    }
}

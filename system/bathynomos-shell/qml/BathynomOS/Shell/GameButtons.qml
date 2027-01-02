pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// What the buttons of the controller do in one game: a layout, then the
// controller with each button beside it, and what it does.
Item {
    id: root

    required property ShellController shell
    required property Metrics metrics
    // Whether the page has the focus, and its edges answer.
    required property bool active
    readonly property var buttons: shell.controllerButtons
    readonly property bool onLayout: shell.buttonsFocus < 0
    readonly property var focusedButton: buttons[shell.buttonsFocus] ?? null
    readonly property var drawing: shell.controllerDrawing
    // The rows of each side and their gaps fit in its room, unless their text
    // would not: a side too long then scrolls.
    readonly property real leastStep: metrics.bodyLine + 2 * metrics.focusFrameWidth + metrics.space1
    readonly property real calloutStep: Math.max(leastStep, Math.min(metrics.calloutHeight + metrics.space1, ...[...buttons, drawing.directions].map(callout => (room(callout.left) - callout.group * groupGap) / (callout.row + 1))))
    readonly property real calloutHeight: calloutStep - metrics.space1
    readonly property real calloutWidth: metrics.narrow ? metrics.calloutWidth : Math.min(metrics.calloutWidth, (width - 2 * metrics.marginX) * 0.28)
    readonly property real calloutsTop: metrics.contentTop + (metrics.narrow ? 0 : layoutRow.height + metrics.space4)
    readonly property real groupGap: metrics.narrow ? metrics.space3 : metrics.space4
    readonly property real calloutsLeft: width - metrics.marginX - calloutWidth
    readonly property var hints: [
        ...(!shell.resetsButtons ? [] : [
                {
                    button: HintBar.Action,
                    //: What a button does: the buttons of the game are again as Settings has them.
                    label: qsTr("Reset")
                }
            ]),
        {
            button: HintBar.Back,
            label: qsTr("Back")
        },
        onLayout ? {
            button: HintBar.LeftRight,
            //: What left and right do on a setting: they go through its choices.
            label: qsTr("Adjust")
        } : {
            button: HintBar.Accept,
            label: qsTr("Choose")
        }
    ]

    function layoutName(layout) {
        switch (layout) {
        case Shell.OriginalGameLayout:
            return Strings.buttonLayout(Shell.OriginalLayout);
        case Shell.MatchingGameLayout:
            return Strings.buttonLayout(Shell.MatchingLabels);
        case Shell.CustomGameLayout:
            //: The layout of the buttons of a game: the player's own.
            return qsTr("Custom");
        default:
            //: The layout of the buttons of a game: the one chosen in Settings.
            return qsTr("Same as Settings");
        }
    }

    function layoutDescription(layout) {
        switch (layout) {
        case Shell.OriginalGameLayout:
            return qsTr("Each button is where the game's own controller had it.");
        case Shell.MatchingGameLayout:
            return qsTr("A is on the button marked A, when your controller has one.");
        case Shell.CustomGameLayout:
            return qsTr("The buttons you chose for this game.");
        default:
            //: "Buttons in games" is the name of a setting.
            return qsTr("The choice of Buttons in games, in Settings.");
        }
    }

    function isFace(button) {
        return [Controller.TopButton, Controller.LeftButton, Controller.RightButton, Controller.BottomButton].includes(button);
    }

    // The height for the callouts of a side: the description is under the left one.
    function room(left) {
        return (left ? description.y - metrics.space1 : metrics.contentBottom) - calloutsTop;
    }

    // How far down its side a callout is.
    function depth(callout) {
        return callout.row * calloutStep + callout.group * groupGap;
    }

    function callouts(left) {
        return [...buttons, drawing.directions].filter(callout => callout.left === left);
    }

    function deepest(left) {
        return Math.max(0, ...callouts(left).map(depth));
    }

    // How much of a side is scrolled away, by whole callouts: nothing from its
    // first one, and at least what does not fit from its last. The other side
    // goes along.
    function scrolled(left) {
        if (onLayout || focusedButton === null)
            return 0;
        const past = depth(focusedButton) / Math.max(1, deepest(focusedButton.left));
        const least = past * Math.max(0, deepest(left) + calloutHeight - room(left));
        return Math.min(deepest(left), ...callouts(left).map(depth).filter(top => top > least - 1));
    }

    function calloutTop(callout) {
        return calloutsTop + depth(callout) - scrolled(callout.left);
    }

    // Whether the whole of a callout is where they show, but for rounding.
    function showsCallout(callout) {
        const top = calloutTop(callout) - calloutsTop;
        return top > -1 && top + calloutHeight < room(callout.left) + 1;
    }

    // Where the line of a button ends on the drawing, in its units, and where
    // it turns if it does not go beside it; -1 for the directions.
    function lineOf(button) {
        return drawing.lines.find(line => line.button === button) ?? {
            x: drawing.faceLineX,
            y: drawing.faceLineY
        };
    }

    transform: Nudge {
        id: nudge

        metrics: root.metrics
    }

    MenuRow {
        id: layoutRow

        // On a narrow screen, it is on the line of the title, without room for
        // its label.
        x: root.metrics.narrow ? root.width - root.metrics.marginX - width : (root.width - width) / 2
        y: root.metrics.narrow ? root.metrics.marginTop + (root.metrics.statusBarHeight - height) / 2 : root.metrics.contentTop
        width: root.metrics.narrow ? root.metrics.buttonLayoutWidth : Math.min(root.metrics.dialogWidth, root.width - 2 * root.metrics.marginX)
        color: focused ? Tokens.bgElevated : Tokens.bgRaised
        metrics: root.metrics
        text: root.metrics.narrow ? "" : qsTr("Button layout")
        value: root.layoutName(root.shell.gameLayout)
        focused: root.onLayout && root.active
    }

    ControllerDrawing {
        id: controller

        readonly property real room: root.calloutsLeft - root.metrics.marginX - root.calloutWidth - 2 * root.metrics.calloutGap
        readonly property real maxHeight: description.y - root.metrics.space3 - y

        function pointX(x) {
            return controller.x + (x - drawing.left) * factor;
        }

        function pointY(y) {
            return controller.y + (y - drawing.top) * factor;
        }

        anchors.horizontalCenter: parent.horizontalCenter
        // The lines of the first callouts pass above it.
        y: root.calloutsTop + root.calloutHeight / 2 + root.metrics.space4
        width: Math.min(room, maxHeight * drawing.width / drawing.height)
        drawing: root.drawing
        litButton: root.focusedButton?.place ?? -1
    }

    // The face buttons share a line, which ends on the circle around them.
    Rectangle {
        readonly property bool lit: root.isFace(root.focusedButton?.place)

        x: controller.pointX(root.drawing.faceX) - width / 2
        y: controller.pointY(root.drawing.faceY) - height / 2
        width: 2 * root.drawing.faceRadius * controller.factor
        height: width
        radius: width / 2
        color: "transparent"
        border.color: lit ? Tokens.focusRing : Tokens.textDisabled
        border.width: lit ? root.metrics.calloutLineLit : root.metrics.calloutLine
    }

    component Line: CalloutLine {
        // As `lineOf` tells.
        required property var line
        required property bool onLeft

        anchors.fill: parent
        metrics: root.metrics
        fromX: onLeft ? root.metrics.marginX + root.calloutWidth : root.calloutsLeft
        turnX: line.turn === undefined ? fromX + (onLeft ? 1 : -1) * root.metrics.calloutGap / 2 : controller.pointX(line.turn)
        toX: controller.pointX(line.x)
        toY: controller.pointY(line.y)
    }

    Line {
        visible: directions.visible
        lit: false
        onLeft: directions.onLeft
        fromY: directions.y + directions.height / 2
        line: root.lineOf(-1)
    }

    // The directions of the game stay where they are.
    ButtonCallout {
        id: directions

        x: onLeft ? root.metrics.marginX : root.calloutsLeft
        y: root.calloutTop(root.drawing.directions)
        visible: root.showsCallout(root.drawing.directions)
        width: root.calloutWidth
        height: root.calloutHeight
        metrics: root.metrics
        color: "transparent"
        tint: Tokens.textTertiary
        onLeft: root.drawing.directions.left
        //: What the D-pad does in a game.
        text: qsTr("Directions")

        ButtonGlyph {
            name: "xbox_dpad"
            size: root.metrics.calloutGlyph
            color: Tokens.textTertiary
        }
    }

    Repeater {
        model: root.buttons

        delegate: Item {
            id: button

            required property int index
            required property var modelData
            readonly property int place: modelData.place
            readonly property bool onLeft: modelData.left
            readonly property bool isFocused: index === root.shell.buttonsFocus

            anchors.fill: parent
            visible: root.showsCallout(modelData)
            z: isFocused ? 1 : 0

            Line {
                // The first of the face buttons has the line of all four.
                visible: button.place === Controller.TopButton || !root.isFace(button.place)
                lit: button.isFocused || button.place === Controller.TopButton && root.isFace(root.focusedButton?.place)
                onLeft: button.onLeft
                fromY: callout.y + callout.height / 2
                line: root.lineOf(button.place)
            }

            ButtonCallout {
                id: callout

                x: button.onLeft ? root.metrics.marginX : root.calloutsLeft
                y: root.calloutTop(button.modelData)
                width: root.calloutWidth
                height: root.calloutHeight
                metrics: root.metrics
                onLeft: button.onLeft
                focused: button.isFocused && root.active
                tint: button.modelData.mark < 0 && !focused ? Tokens.textTertiary : Tokens.textPrimary
                text: button.modelData.mark < 0 ? "\u2013" : Strings.gameButton(button.modelData.mark)

                PrintedMark {
                    metrics: root.metrics
                    size: root.metrics.calloutGlyph
                    button: button.modelData
                    buttonLabels: root.shell.buttonLabels
                    color: callout.focused ? callout.tint : Tokens.textSecondary
                }
            }
        }
    }

    component SideIndicator: ScrollIndicator {
        required property bool onLeft

        y: root.calloutsTop
        height: root.room(onLeft)
        metrics: root.metrics
        total: root.deepest(onLeft) + root.calloutHeight
        shown: root.room(onLeft)
        from: root.scrolled(onLeft)
    }

    SideIndicator {
        x: root.metrics.marginX - root.metrics.scrollIndicatorGap - width
        onLeft: true
    }

    SideIndicator {
        x: root.calloutsLeft + root.calloutWidth + root.metrics.scrollIndicatorGap
        onLeft: false
    }

    // Two lines high, whatever it says, so that the focus moves nothing.
    Item {
        id: description

        x: root.metrics.marginX
        y: root.height - root.metrics.descriptionBottom - height
        // The line of the lowest button crosses the right half. On a narrow
        // screen it slants down to its callout, whose left the text keeps clear.
        width: root.metrics.narrow ? root.calloutsLeft - root.metrics.space7 - x : Math.min(root.metrics.readingWidth, root.width / 2 - x)
        height: 2 * (root.metrics.narrow ? root.metrics.captionLine : root.metrics.bodyLine)

        component Description: UiText {
            metrics: root.metrics
            textStyle: root.metrics.narrow ? UiText.Caption : UiText.Body
            color: Tokens.textSecondary
            wrapMode: Text.Wrap
            maximumLineCount: 2
            elide: Text.ElideRight
        }

        Description {
            visible: root.onLayout
            anchors.bottom: parent.bottom
            width: parent.width
            text: root.layoutDescription(root.shell.gameLayout)
        }

        PrintedMark {
            id: focusedGlyph

            visible: !root.onLayout
            anchors.left: parent.left
            anchors.verticalCenter: focusedText.verticalCenter
            metrics: root.metrics
            size: root.metrics.calloutGlyph
            button: root.focusedButton
            buttonLabels: root.shell.buttonLabels
        }

        Description {
            id: focusedText

            visible: !root.onLayout
            anchors.left: focusedGlyph.right
            anchors.leftMargin: root.metrics.hintGlyphGap
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            text: {
                const mark = root.focusedButton?.mark ?? -1;
                if (mark < 0)
                    //: After the drawing of a button of the player's controller.
                    return qsTr("on your controller does nothing in this game.");
                //: After the drawing of a button of the player's controller. %1 is a button of the game's own console, such as "A" or "Start".
                return qsTr("on your controller is %1 in this game.").arg(Strings.gameButton(mark));
            }
        }
    }

    Connections {
        target: root.shell
        enabled: root.active

        function onBoundaryReached(direction) {
            nudge.play(direction);
        }
    }
}

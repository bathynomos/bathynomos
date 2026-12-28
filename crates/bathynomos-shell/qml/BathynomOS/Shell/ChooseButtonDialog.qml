pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// What a button of the controller is to do in a game: the buttons of the
// game's own console, each with the button that does it now.
DialogTemplate {
    id: root

    readonly property var button: shell.controllerButtons[shell.buttonsFocus]
    // Such a button repeats another, and takes nothing from it.
    readonly property bool onBack: [Controller.L4Button, Controller.R4Button, Controller.L5Button, Controller.R5Button].includes(button?.place)

    shown: shell.choosingButton
    cardWidth: metrics.choiceWidth
    hints: [
        {
            button: HintBar.Back,
            label: qsTr("Cancel")
        },
        {
            button: HintBar.Accept,
            label: qsTr("Choose")
        }
    ]

    Row {
        id: title

        spacing: root.metrics.space3

        PrintedMark {
            anchors.verticalCenter: parent.verticalCenter
            metrics: root.metrics
            button: root.button
            buttonLabels: root.shell.buttonLabels
            color: Tokens.textPrimary
        }

        UiText {
            anchors.verticalCenter: parent.verticalCenter
            metrics: root.metrics
            textStyle: UiText.Heading
            //: The title of a list of the buttons of a game's own console, after the drawing of a button of the player's controller.
            text: qsTr("acts in this game as")
        }
    }

    Item {
        readonly property real room: root.maxContentHeight - title.height - root.metrics.space5
        readonly property real rowHeight: list.items[0]?.height ?? root.metrics.rowHeight

        width: parent.width
        height: Math.min(list.contentHeight, Math.floor(room / rowHeight) * rowHeight)

        RowList {
            id: list

            anchors.fill: parent
            metrics: root.metrics
            focusIndex: root.shell.buttonChoiceFocus

            Repeater {
                model: root.shell.gameButtonChoices

                delegate: RowFrame {
                    id: row

                    required property int index
                    required property var modelData
                    readonly property bool isCurrent: modelData.current
                    readonly property bool isNothing: modelData.mark < 0

                    y: list.places[index]?.top ?? 0
                    width: list.width
                    metrics: root.metrics
                    focused: index === root.shell.buttonChoiceFocus && root.active

                    UiText {
                        anchors.left: parent.left
                        anchors.leftMargin: row.contentX
                        anchors.verticalCenter: parent.verticalCenter
                        metrics: root.metrics
                        //: What a button on the back of the controller does in a game: nothing.
                        text: row.isNothing ? qsTr("Nothing") : Strings.gameButton(row.modelData.mark)
                    }

                    Row {
                        anchors.right: parent.right
                        anchors.rightMargin: root.metrics.rowPadding
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: root.metrics.space3

                        UiText {
                            visible: row.isCurrent || row.focused && !row.isNothing
                            anchors.verticalCenter: parent.verticalCenter
                            metrics: root.metrics
                            textStyle: UiText.Caption
                            color: Tokens.textSecondary
                            text: {
                                if (row.isCurrent)
                                    //: Of the button of a list that is chosen now.
                                    return qsTr("Current");
                                if (root.onBack)
                                    //: Before the drawing of a button of the controller, which does this too and goes on doing it.
                                    return qsTr("Also on");
                                //: Before the drawing of a button of the controller: choosing this one makes the two trade places.
                                return root.button?.mark >= 0 ? qsTr("Trades with") :
                                //: Before the drawing of a button of the controller, which does this now and will do nothing.
                                qsTr("Taken from");
                            }
                        }

                        PrintedMark {
                            visible: !row.isCurrent && !row.isNothing
                            anchors.verticalCenter: parent.verticalCenter
                            metrics: root.metrics
                            button: row.modelData
                            buttonLabels: root.shell.buttonLabels
                            color: row.focused ? row.tint : Tokens.textSecondary
                        }
                    }
                }
            }
        }

        ScrollIndicator {
            anchors.left: parent.right
            anchors.leftMargin: root.metrics.space3
            height: parent.height
            metrics: root.metrics
            total: list.contentHeight
            shown: list.height
            from: list.scroll
        }
    }
}

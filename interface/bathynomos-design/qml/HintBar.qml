pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design

// What the buttons do on this screen, at the bottom margin; the caller
// places it across. The primary action last. `hints` is a list of
// `{ button, label }`, `button` a HintBar.Button.
Row {
    id: root

    enum Button {
        Accept,
        Back,
        LeftRight,
        UpDown,
        Action,
        Menu,
        Home,
        // L2 and R2.
        Jump
    }

    required property Metrics metrics
    required property int buttonLabels
    // Whether the right face button accepts and the bottom one goes back, as
    // on Nintendo's consoles.
    property bool confirmsRight: false
    property var hints: []
    property color color: Tokens.textPrimary
    // Whether a finger can tap the hint of back.
    property bool takesTouch: false

    signal backTapped(int finger)

    // Accept is the bottom face button and back the right one, unless
    // confirmsRight swaps them; action is the top one and menu the one on the
    // right of the middle.
    function glyph(button) {
        switch (button) {
        case HintBar.LeftRight:
            return "xbox_dpad_horizontal_outline";
        case HintBar.UpDown:
            return "xbox_dpad_vertical_outline";
        case HintBar.Back:
            return ControllerGlyphs.glyph(confirmsRight ? Controller.BottomButton : Controller.RightButton, buttonLabels);
        case HintBar.Action:
            return ControllerGlyphs.glyph(Controller.TopButton, buttonLabels);
        case HintBar.Menu:
            return ControllerGlyphs.glyph(Controller.StartButton, buttonLabels);
        case HintBar.Home:
            return ControllerGlyphs.glyph(Controller.HomeButton, buttonLabels);
        default:
            return ControllerGlyphs.glyph(confirmsRight ? Controller.RightButton : Controller.BottomButton, buttonLabels);
        }
    }

    function glyphs(button): list<string> {
        if (buttonLabels === Controller.Keyboard) {
            const key = place => ControllerGlyphs.key(place);
            switch (button) {
            case HintBar.LeftRight:
                return [key(Controller.DpadLeftButton), key(Controller.DpadRightButton)];
            case HintBar.UpDown:
                return [key(Controller.DpadUpButton), key(Controller.DpadDownButton)];
            case HintBar.Jump:
                return ["keyboard_shift_icon", key(Controller.DpadUpButton), key(Controller.DpadDownButton)];
            }
        }
        if (button === HintBar.Jump)
            return [Controller.L2Button, Controller.R2Button].map(trigger => ControllerGlyphs.glyph(trigger, buttonLabels));
        return [glyph(button)];
    }

    anchors.bottom: parent.bottom
    anchors.bottomMargin: metrics.marginBottom
    spacing: metrics.hintGap

    Repeater {
        model: root.buttonLabels === Controller.Remote ? [] : root.hints

        delegate: Row {
            id: hint

            required property var modelData

            spacing: root.metrics.hintGlyphGap
            transform: Lift {
                target: hint
                focused: false
                touched: tap.pressed
            }

            Tap {
                id: tap

                metrics: root.metrics
                enabled: root.takesTouch && hint.modelData.button === HintBar.Back
                onTapped: point => root.backTapped(point.id)
            }

            Repeater {
                model: root.glyphs(hint.modelData.button)

                delegate: ButtonGlyph {
                    required property string modelData

                    name: modelData
                    size: root.metrics.glyphSize
                    color: root.color
                }
            }

            UiText {
                anchors.verticalCenter: parent.verticalCenter
                metrics: root.metrics
                textStyle: UiText.Label
                width: Math.min(implicitWidth, root.metrics.hintLabelWidth)
                color: root.color
                elide: Text.ElideRight
                text: hint.modelData.label
            }
        }
    }
}

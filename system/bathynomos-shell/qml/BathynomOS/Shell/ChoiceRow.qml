pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// A row of a list the player chooses from: a label, smaller under it what
// tells it from its like, and on the right a value and a check, if any. They go
// down to the second line when the label needs the room, then under the detail when
// that line does not hold both.
RowFrame {
    id: root

    // The player whose dot leads the row; 0 for none.
    property int player: 0
    // The file of the picture of an achievement, which leads its row; null for
    // another row.
    property var picture: null
    // Whether that achievement is locked.
    property bool locked: false
    property alias text: label.text
    property alias detail: detail.text
    // The file of the picture of the profile that the detail names; null without one.
    property var avatar: null
    property alias value: valueText.text
    property bool checked: false
    // Whether something about it is on its way.
    property bool busy: false
    property color checkColor: tint

    readonly property real room: width - contentX - metrics.rowPadding
    readonly property real besideTrailing: room - trailing.width - metrics.space3
    readonly property bool stacked: stacks(root.text, root.value, root.checked)

    // Whether this row would put `value` under the label `text`.
    function stacks(text: string, value: string, checked: bool): bool {
        // A call does not make a binding follow the font.
        void body.font;
        return value !== "" && body.advanceWidth(text) + metrics.space3 + body.advanceWidth(value) > valueRoom(checked);
    }

    // Whether the value of `row`, an entry of a ChoiceList, goes under its detail, on as
    // many lines as it takes.
    function isTall(row: var): bool {
        const value = row.value ?? "";
        const checked = row.checked ?? false;
        if (!stacks(row.text, value, checked))
            return false;
        void caption.font;
        const before = row.detail ? detailX(row.avatar ?? null) + caption.advanceWidth(row.detail) + metrics.space3 : 0;
        return before + body.advanceWidth(value) > valueRoom(checked);
    }

    // Whether `value`, under the label, takes several lines.
    function wraps(value: string, checked: bool): bool {
        void body.font;
        return body.advanceWidth(value) > valueRoom(checked);
    }

    function detailX(avatar: var): real {
        return avatar !== null ? metrics.captionLine + metrics.space2 : 0;
    }

    function valueRoom(checked: bool): real {
        return room - (checked ? trailing.spacing + metrics.chevronSize : 0);
    }

    leadingWidth: {
        if (picture !== null)
            return metrics.rowArt;
        return player > 0 || icon !== "" ? metrics.iconRow : 0;
    }
    readonly property bool tall: isTall(root)
    readonly property int valueHeight: valueText.lineCount * metrics.bodyLine
    readonly property int detailHeight: root.detail !== "" ? metrics.captionLine : 0
    readonly property int underHeight: {
        if (tall)
            return detailHeight + valueHeight;
        return stacked ? valueHeight : detailHeight;
    }

    textHeight: metrics.bodyLine + underHeight

    FontMetrics {
        id: body

        font: label.font
    }

    FontMetrics {
        id: caption

        font: detail.font
    }

    Loader {
        x: root.metrics.rowPadding
        anchors.verticalCenter: parent.verticalCenter
        width: root.metrics.rowArt
        height: width
        active: root.picture !== null

        sourceComponent: AchievementPicture {
            metrics: root.metrics
            picture: root.picture
            locked: root.locked
        }
    }

    PlayerDot {
        visible: root.player > 0
        x: root.metrics.rowPadding + (root.leadingWidth - width) / 2
        anchors.verticalCenter: parent.verticalCenter
        metrics: root.metrics
        player: root.player
    }

    Item {
        x: root.contentX
        anchors.verticalCenter: parent.verticalCenter
        height: root.textHeight

        UiText {
            id: label

            width: root.stacked ? root.room : root.besideTrailing
            height: root.metrics.bodyLine
            metrics: root.metrics
            elide: Text.ElideRight
            color: root.tint
        }

        UiText {
            id: detail

            anchors.top: label.bottom
            anchors.topMargin: root.tall ? 0 : Math.round((root.underHeight - height) / 2)
            visible: text !== ""
            x: root.detailX(root.avatar)
            width: (root.tall ? root.room : root.besideTrailing) - x
            height: root.metrics.captionLine
            metrics: root.metrics
            textStyle: UiText.Caption
            elide: Text.ElideRight
            color: Tokens.textSecondary
        }

        Avatar {
            id: portrait

            anchors.verticalCenter: detail.verticalCenter
            visible: root.avatar !== null
            width: root.metrics.captionLine
            metrics: root.metrics
            picture: root.avatar ?? ""
        }
    }

    Row {
        id: trailing

        anchors.right: parent.right
        anchors.rightMargin: root.metrics.rowPadding
        anchors.verticalCenter: parent.verticalCenter
        anchors.verticalCenterOffset: root.stacked ? (root.textHeight - root.valueHeight) / 2 : 0
        spacing: root.metrics.space2

        UiText {
            id: valueText

            anchors.verticalCenter: parent.verticalCenter
            width: root.stacked ? Math.min(implicitWidth, root.valueRoom(root.checked)) : implicitWidth
            horizontalAlignment: Text.AlignRight
            wrapMode: root.tall ? Text.Wrap : Text.NoWrap
            metrics: root.metrics
            color: root.focused || root.held ? root.tint : Tokens.textSecondary
        }

        Loader {
            active: root.busy
            visible: active
            anchors.verticalCenter: parent.verticalCenter
            sourceComponent: Spinner {
                metrics: root.metrics
            }
        }

        Icon {
            visible: root.checked
            anchors.verticalCenter: parent.verticalCenter
            size: root.metrics.chevronSize
            name: "check"
            color: root.checkColor
        }
    }
}

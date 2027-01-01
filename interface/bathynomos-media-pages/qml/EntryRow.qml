import QtQuick
import BathynomOS.Design

// One of a list: an episode, a song, a chapter.
Item {
    id: root

    required property Metrics metrics
    required property string name
    // What is under the name; empty for none.
    property string by
    // At the right, such as how long it is.
    property string value
    property url cover
    // How far it is under others, such as a part of a chapter.
    property int deep: 0
    // It is the one that plays.
    property bool marked: false
    property string mark: "speaker-high"
    // What the list has at its right.
    property real tail: 0
    property bool focused: false

    // A finger touched it, or stayed on it.
    signal chosen
    signal held

    implicitHeight: Math.max(metrics.rowHeight, words.height + 2 * metrics.space3)

    TapHandler {
        id: finger

        acceptedDevices: PointerDevice.TouchScreen
        onTapped: root.chosen()
        onLongPressed: root.held()
    }

    RowFrame {
        anchors.fill: parent
        metrics: root.metrics
        focused: root.focused
        touched: finger.pressed
    }

    CoverArt {
        id: art

        x: root.metrics.rowPadding
        anchors.verticalCenter: parent.verticalCenter
        width: height
        height: words.height
        visible: covered
        cover: root.cover
        leftRadius: root.metrics.radiusSmall
        rightRadius: root.metrics.radiusSmall
    }

    Column {
        id: words

        anchors.left: parent.left
        anchors.leftMargin: root.metrics.rowPadding + root.deep * root.metrics.space5 + (art.covered ? art.width + root.metrics.space4 : 0)
        anchors.right: sign.visible ? sign.left : value.left
        anchors.rightMargin: root.metrics.space4
        anchors.verticalCenter: parent.verticalCenter

        UiText {
            width: parent.width
            metrics: root.metrics
            text: root.name
            elide: Text.ElideRight
        }

        UiText {
            width: parent.width
            visible: text !== ""
            metrics: root.metrics
            textStyle: UiText.Caption
            color: Tokens.textSecondary
            text: root.by
            elide: Text.ElideRight
        }
    }

    Icon {
        id: sign

        anchors.right: value.left
        anchors.rightMargin: root.metrics.space3
        anchors.verticalCenter: parent.verticalCenter
        visible: root.marked
        size: root.metrics.chevronSize
        name: root.mark
        color: Tokens.textPrimary
    }

    UiText {
        id: value

        anchors.right: parent.right
        anchors.rightMargin: root.metrics.rowPadding + root.tail
        anchors.verticalCenter: parent.verticalCenter
        metrics: root.metrics
        textStyle: UiText.Label
        color: Tokens.textSecondary
        text: root.value
    }
}

import QtQuick
import Hearth.Design

// A QR code, dark on a white square whatever is behind it. It takes at most
// `size`, in whole pixels for each module: a camera reads sharp edges best.
Rectangle {
    id: root

    required property Metrics metrics
    // What it reads; no code shows while it is empty.
    required property string text
    property real size: metrics.qrCodeSize
    readonly property int side: QrCodes.side(text)
    readonly property int module: side > 0 ? Math.max(1, Math.floor(size / side)) : 0
    readonly property list<int> runs: QrCodes.runs(text)

    visible: text !== ""
    implicitWidth: side * module
    implicitHeight: implicitWidth
    radius: metrics.radiusMedium
    color: Tokens.accent

    Repeater {
        model: root.visible ? root.runs.length / 3 : 0

        Rectangle {
            required property int index

            x: root.runs[3 * index] * root.module
            y: root.runs[3 * index + 1] * root.module
            width: root.runs[3 * index + 2] * root.module
            height: root.module
            color: Tokens.textOnAccent
        }
    }
}

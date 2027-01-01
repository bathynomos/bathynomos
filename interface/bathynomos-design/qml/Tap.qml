import QtQuick
import BathynomOS.Design

// A finger on its parent, which reaches at least `touchTarget` each way. It
// taps as it lifts, unless it moved as far as a scroll takes to start.
TapHandler {
    required property Metrics metrics
    // Nothing behind its parent takes the same finger, not even what scrolls.
    property bool alone: false

    // However long it stays.
    longPressThreshold: 0
    gesturePolicy: alone ? TapHandler.ReleaseWithinBounds : TapHandler.DragThreshold
    acceptedDevices: PointerDevice.TouchScreen
    margin: Math.max(0, metrics.touchTarget - Math.min(parent.width, parent.height)) / 2
}

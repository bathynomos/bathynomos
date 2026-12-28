import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// The time of day, hours and minutes in the locale's hour cycle.
UiText {
    font.pixelSize: metrics.clockSize
    font.features: {
        "pnum": 1
    }
    text: WallClock.time
}

import QtQuick
import BathynomOS.Design

// How a page takes the place of another: `CrossFade on opacity {}`.
Behavior {
    NumberAnimation {
        duration: Tokens.durationSlow
        easing.type: Tokens.easingMove
    }
}

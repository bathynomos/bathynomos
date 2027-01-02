import QtQuick
import QtQuick.Controls
import BathynomOS.Companion

// Something in a list that can be chosen.
ItemDelegate {
    // The style of macOS fills the chosen one with a strong colour, and has no other for the text on
    // it. Its others are as light as a button, whatever they are on.
    readonly property bool filled: Look.style === "macOS"

    palette.highlight: filled ? Qt.alpha(Look.palette.windowText, Tokens.chosen) : Look.palette.highlight
    palette.button: filled ? "transparent" : Look.palette.button
}

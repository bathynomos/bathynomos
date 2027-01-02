import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// An icon whose colour says how good or bad its news is.
Icon {
    id: root

    // A Shell.Tone.
    required property int tone

    color: {
        switch (tone) {
        case Shell.SuccessTone:
            return Tokens.success;
        case Shell.WarningTone:
            return Tokens.warning;
        case Shell.DangerTone:
            return Tokens.danger;
        default:
            return Tokens.textPrimary;
        }
    }
}

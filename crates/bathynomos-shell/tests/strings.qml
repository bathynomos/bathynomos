import QtQml
import BathynomOS.Shell

QtObject {
    id: root

    property int failures: 0

    function check(shown: string, expected: string) {
        if (shown !== expected) {
            console.error(`failed: “${shown}” in place of “${expected}”`);
            failures += 1;
        }
    }

    Component.onCompleted: {
        check(Strings.filled("%1 in %2", ["Voyage%2C Deluxe.sfc", "Games.zip"]), "Voyage%2C Deluxe.sfc in Games.zip");
        check(Strings.filled("Check that %1 shows %2.", ["%1", "042042"]), "Check that %1 shows 042042.");
        check(Strings.filled("%2: %1", ["%2", "%1"]), "%1: %2");
        Qt.exit(failures);
    }
}

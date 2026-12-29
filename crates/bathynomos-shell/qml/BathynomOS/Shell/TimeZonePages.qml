import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// The lists a time zone is chosen from: the regions, then over them the
// cities of one.
Item {
    id: root

    required property ShellController shell
    required property Metrics metrics
    required property bool showsFocus

    component Page: ChoicePage {
        anchors.fill: parent
        metrics: root.metrics
        showsFocus: root.showsFocus
    }

    Page {
        visible: root.shell.zoneRegion >= 0 && root.shell.zoneCity < 0
        title: qsTr("Time zone")
        rows: root.shell.zoneRegions.map(region => ({
                    text: Strings.zoneRegion(region)
                }))
        focusIndex: root.shell.zoneRegion
    }

    Page {
        id: cities

        visible: root.shell.zoneCity >= 0
        title: Strings.zoneRegion(root.shell.zoneRegions[root.shell.zoneRegion] ?? -1)
        rows: root.shell.zoneCities.map((city, i) => ({
                    text: city.name,
                    value: Strings.offset(city.offset),
                    checked: i === root.shell.zoneCurrentCity
                }))
        focusIndex: root.shell.zoneCity
    }

    Connections {
        target: root.shell
        enabled: root.shell.zoneCity >= 0

        function onLetterReached(letter) {
            cities.showLetter(letter);
        }
    }
}

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// The pages that About opens: the legal notices, the list of what the console is
// made of, and the text of the licences of one component.
Item {
    id: root

    required property ShellController shell
    required property Metrics metrics
    required property bool showsFocus
    readonly property list<string> notices: [
        //: %1 is a year, such as "2026".
        qsTr("Copyright © %1 The BathynomOS Authors").arg("2026"),
        qsTr("BathynomOS is free software. You can share it and change it under the terms of the GNU General Public License, version 3 or any later version, as published by the Free Software Foundation."),
        qsTr("BathynomOS comes without any warranty, to the extent permitted by law. That licence gives the full terms."),
        //: %1 is the name of the page that lists them.
        qsTr("BathynomOS also contains software, typefaces, pictures and sounds made by others, each under its own licence. You can read them all in “%1”.").arg(Strings.licences),
        //: %1 is the address of a page.
        qsTr("The source code of BathynomOS, and that of the free software it contains, can be downloaded for free. How to get it is explained at %1.").arg("github.com/bathynomos/bathynomos/blob/main/docs/sources.md"),
        qsTr("The names and trademarks of consoles, games and other products belong to their respective owners. BathynomOS is an independent project: these owners do not make, sponsor or approve it."),
        qsTr("BathynomOS comes without any game. Only use games that you have the right to use.")
    ]

    TextPage {
        id: legalNotices

        anchors.fill: parent
        metrics: root.metrics
        visible: root.shell.settingsPlace === Shell.AtLegalNotices
        title: Strings.legalNotices
        paragraphs: root.notices
        onScrolled: (start, end) => root.shell.textScrolled(start, end)
    }

    ChoicePage {
        id: licences

        anchors.fill: parent
        metrics: root.metrics
        visible: root.shell.settingsPlace === Shell.AtLicences
        title: Strings.licences
        rows: !visible ? [] : root.shell.components.map(component => ({
                    text: component.name,
                    // On a narrow screen, the explanation says it.
                    value: root.metrics.narrow ? "" : Strings.licence(component.licences)
                }))
        focusIndex: visible ? root.shell.settingsPageFocus : -1
        showsFocus: root.showsFocus
    }

    TextPage {
        id: licenceText

        anchors.fill: parent
        metrics: root.metrics
        visible: root.shell.settingsPlace === Shell.AtLicenceText
        title: visible ? root.shell.componentName(root.shell.settingsPageFocus) : ""
        summary: visible ? Strings.allLicences(root.shell.componentLicences(root.shell.settingsPageFocus)) : ""
        //: In place of the text of a licence.
        paragraphs: root.shell.licenceText.length > 0 ? root.shell.licenceText : [qsTr("This text can't be read.")]
        onScrolled: (start, end) => root.shell.textScrolled(start, end)
    }

    Connections {
        target: root.shell

        function onLetterReached(letter) {
            if (licences.visible)
                licences.showLetter(letter);
        }

        function onTextScrollRequested(page, forward) {
            (legalNotices.visible ? legalNotices : licenceText).scroll(page, forward);
        }
    }
}

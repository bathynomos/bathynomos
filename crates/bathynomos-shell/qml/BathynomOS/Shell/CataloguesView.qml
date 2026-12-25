pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// The catalogues that the player added, over the page "Add", or the page of one
// with the games and apps that it offers. Their last row adds one, or removes
// it.
Item {
    id: root

    required property ShellController shell
    required property Metrics metrics
    // Whether the focused element is drawn focused.
    required property bool showsFocus
    // Whether the screen has the focus, and its edges answer.
    property bool active: false

    readonly property bool onPage: shell.catalogueOpen
    readonly property var catalogue: shell.catalogue
    // Converted once for all the rows: a catalogue may offer thousands of programs.
    readonly property var offers: shell.catalogueOffers
    readonly property var hints: [
        {
            button: HintBar.Back,
            label: qsTr("Back")
        },
        {
            button: HintBar.Accept,
            label: qsTr("Choose")
        }
    ]

    function body(): string {
        if (!onPage)
            return qsTr("Lists of games and apps that other people publish. BathynomOS doesn't check what they offer.");
        switch (catalogue.standing) {
        case Shell.CatalogueWaits:
            //: %1 is the address of a catalogue, such as "example.org/games".
            return qsTr("%1 has not answered yet. Connect the console to a network, then open this page again.").arg(catalogue.address);
        case Shell.CatalogueAsked:
            //: %1 is the address of a catalogue, such as "example.org/games".
            return qsTr("%1 has not answered yet.").arg(catalogue.address);
        case Shell.CatalogueSilent:
            return Strings.catalogueSilent(catalogue.address);
        case Shell.CatalogueNotDownloaded:
            return Strings.catalogueNotDownloaded(catalogue.address);
        case Shell.CatalogueNotFound:
            //: %1 is the address of a catalogue, such as "example.org/games".
            return qsTr("Nothing at %1 is a catalogue.").arg(catalogue.address);
        case Shell.CatalogueTooRecent:
            //: %1 is the address of a catalogue, such as "example.org/games".
            return qsTr("%1 needs a newer BathynomOS.").arg(catalogue.address);
        case Shell.CatalogueNotBathynomos:
            //: %1 is the address of a catalogue, such as "example.org/games".
            return qsTr("%1 passes itself off as BathynomOS's: what it offers isn't shown.").arg(catalogue.address);
        default:
            //: %1 is the address of a catalogue, such as "example.org/games".
            return qsTr("From %1. Not checked by BathynomOS.").arg(catalogue.address);
        }
    }

    // What a row shows of a catalogue, or of a game or an app that one offers.
    function entry(index: int): var {
        if (onPage) {
            const offer = offers[index];
            return {
                text: offer.title,
                value: standing(offer),
                icon: offer.app ? "squares-four" : "game-controller"
            };
        }
        const catalogue = shell.catalogues[index];
        return {
            text: catalogue.name,
            value: known(catalogue),
            icon: catalogue.standing === Shell.CatalogueOnDrive ? "usb" : "books"
        };
    }

    function known(catalogue: var): string {
        switch (catalogue.standing) {
        case Shell.CatalogueOnDrive:
            return qsTr("On the USB drive");
        case Shell.CatalogueWaits:
            return qsTr("Waiting for a network");
        case Shell.CatalogueAsked:
            return "";
        case Shell.CatalogueSilent:
            //: The server of a catalogue of games and apps does not answer.
            return qsTr("No answer");
        case Shell.CatalogueNotFound:
            //: No catalogue of games and apps is at the address.
            return qsTr("Not found");
        case Shell.CatalogueNotDownloaded:
            return Strings.notDownloaded;
        case Shell.CatalogueTooRecent:
            return Strings.needsNewerBathynomos;
        case Shell.CatalogueNotBathynomos:
            //: What a catalogue of games and apps offers is hidden.
            return qsTr("Not shown");
        default:
            return qsTr("%Ln games and apps", "", catalogue.offers);
        }
    }

    function standing(offer: var): string {
        switch (offer.standing) {
        case Shell.OfferUnderWay:
            return qsTr("Being added");
        case Shell.OfferUpdate:
            //: The console has an older version of a game or an app that a catalogue offers.
            return qsTr("Update");
        case Shell.OfferOnConsole:
            return qsTr("Already on the console");
        default:
            return offer.app ? qsTr("App") : qsTr("Game");
        }
    }

    StageTemplate {
        id: stage

        anchors.fill: parent
        shell: root.shell
        metrics: root.metrics
        active: root.active
        titleLines: root.metrics.narrow ? 2 : 3
        //: The title of the page that lists the catalogues of games and apps that the player added.
        title: root.onPage ? root.catalogue.name ?? "" : qsTr("Catalogues")
        body: root.body()

        // Each page scrolls from its own top.
        Loader {
            y: root.metrics.stageControlY(parent.height, height)
            width: parent.width
            height: Math.min(implicitHeight, parent.height)
            sourceComponent: root.onPage ? offerList : catalogues
        }
    }

    Component {
        id: catalogues

        EntryList {
            metrics: root.metrics
            entries: root.shell.catalogues.length
            entry: root.entry
            action: qsTr("Add a catalogue")
            actionIcon: "plus"
            focusIndex: root.shell.cataloguesFocus
            showsFocus: root.showsFocus
        }
    }

    Component {
        id: offerList

        EntryList {
            metrics: root.metrics
            entries: root.offers.length
            entry: root.entry
            // The recipe of the one that was chosen is on its way.
            busyIndex: root.offers.findIndex(offer => offer.standing === Shell.OfferOpening)
            action: qsTr("Remove catalogue")
            actionIcon: "trash"
            focusIndex: root.shell.catalogueFocus
            showsFocus: root.showsFocus
        }
    }
}

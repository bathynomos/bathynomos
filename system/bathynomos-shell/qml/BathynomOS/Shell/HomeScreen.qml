pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// What the primary output shows: the recent row, the library, Settings, the
// installer, the first boot, Add, Import, Profiles, the page of a game or one of
// those it opens, and the panel and dialogs over them. A launch is over it, and
// leaves the place as it was.
//
// Only the recent row and the library live as long as the window: every other page and
// dialog is made as it opens, and goes once it has closed.
WindowContent {
    id: root

    // Tells the page that shows from the others.
    readonly property string page: {
        if (shell.textEntry.open)
            return "text entry";
        if (shell.additionsOpen)
            return "additions";
        if (shell.buttonsOpen)
            return "buttons";
        if (shell.earlierSavesOpen)
            return "earlier saves";
        if (shell.achievementListOpen)
            return "achievements of a game";
        if (itemShows)
            return "game";
        if (shell.firstBootOpen)
            return `first boot, ${firstBootPage()}`;
        if (shell.installerOpen)
            return `installer, step ${shell.installerStep}`;
        if (shell.addOpen)
            return shell.catalogueOpen ? "catalogue" : shell.cataloguesOpen ? "catalogues" : shell.transfersOpen ? "downloads" : shell.elsewhereDetailsOpen ? "elsewhere, a game" : shell.elsewhereOpen ? "elsewhere" : "add";
        if (shell.importOpen)
            return `import, step ${shell.importStep}`;
        if (shell.profilesOpen)
            return `profiles, place ${shell.profilesPlace}`;
        if (shell.achievementsOpen)
            return "achievements";
        if (!shell.settingsOpen)
            return shell.libraryOpen ? "library" : "recent";
        switch (shell.settingsPlace) {
        case Shell.AtUpdateStage:
            return `update, step ${shell.updateStep}`;
        case Shell.AtFactoryReset:
            return "factory reset";
        case Shell.AtPairing:
            return "pairing";
        case Shell.AtPlayerOrder:
            return "player order";
        case Shell.AtAddingDevice:
            return `adding a device, step ${shell.addingDevice.step}`;
        default:
            return "settings";
        }
    }
    readonly property bool takesFocus: [Shell.Home, Shell.SettingsScreen, Shell.InstallerScreen, Shell.FirstBoot, Shell.AddScreen, Shell.ImportScreen, Shell.ProfilesScreen, Shell.AchievementsScreen].includes(shell.screen) && showsFocus
    readonly property bool recentOpen: !shell.libraryOpen && !shell.settingsOpen && !setupOpen && !shell.addOpen && !shell.importOpen && !shell.profilesOpen && !shell.achievementsOpen && !shell.optionsOpen && !itemShows
    readonly property bool libraryOpen: shell.libraryOpen && !shell.optionsOpen && !itemShows
    // Whether the page of a game is open, without one of those over it.
    readonly property bool itemOpen: shell.optionsOpen && !shell.additionsOpen && !shell.buttonsOpen
                                     && !shell.earlierSavesOpen && !shell.achievementListOpen
    // A game launched from its page goes black over it.
    readonly property bool itemShows: itemOpen || launch.leaving !== null && shell.launchedGame >= 0 && !shell.optionsOpen
    readonly property bool elsewhereOpen: shell.addOpen && shell.elsewhereOpen && !shell.elsewhereDetailsOpen
    readonly property bool elsewhereItemOpen: shell.addOpen && shell.elsewhereOpen && shell.elsewhereDetailsOpen
    readonly property bool allAchievementsOpen: shell.achievementsOpen && !shell.achievementListOpen
    // The stages of Settings take its place.
    readonly property bool resetOpen: shell.settingsOpen && shell.settingsPlace === Shell.AtFactoryReset
    readonly property bool updateOpen: shell.settingsOpen && shell.settingsPlace === Shell.AtUpdateStage
    readonly property bool pairingOpen: shell.settingsOpen && shell.settingsPlace === Shell.AtPairing
    readonly property bool playerOrderOpen: shell.settingsOpen && shell.settingsPlace === Shell.AtPlayerOrder
    readonly property bool addingDeviceOpen: shell.settingsOpen && shell.settingsPlace === Shell.AtAddingDevice
    readonly property bool stageOpen: resetOpen || updateOpen || pairingOpen || playerOrderOpen || addingDeviceOpen
    readonly property bool settingsOpen: shell.settingsOpen && !stageOpen
    readonly property bool setupOpen: shell.firstBootOpen || shell.installerOpen
    // Whether the pictures that a profile can have show, in Profiles or in the first boot.
    readonly property bool picturesOpen: (shell.profilesOpen || shell.firstBootOpen) && [Shell.AtProfilePicture, Shell.AtNewProfile].includes(shell.profilesPlace)
    // Whether no layer is over home, so that it shows its focus. A launch is
    // not a layer: the chosen tile stays focused.
    readonly property bool showsFocus: !layered && !shell.optionsOpen && shell.sortingFocus < 0 && !shell.transferOptionsOpen && !shell.textEntry.open
    readonly property bool portrait: height > width
    // Whether a dialog or quick access is over what the window shows.
    readonly property bool layered: shell.screen === Shell.QuickAccess || shell.homeDialog !== Shell.NoDialog || shell.elsewhereVersionsOpen || shell.systemLayerOpen

    // Text entry starts with it for a player who chose none.
    readonly property string defaultName: Strings.defaultName

    onDefaultNameChanged: shell.setDefaultName(defaultName)
    Component.onCompleted: shell.setDefaultName(defaultName)

    // Once the width and the height are both in, as for `narrow`.
    onPortraitChanged: Qt.callLater(reportLayout)

    function leaveFromPage() {
        launch.leaving = gamePage.view?.tile ?? null;
    }

    // Whichever the shell tells first, that the page of a game closes or that the
    // game is launched, the cover leaves from the page.
    onItemOpenChanged: {
        if (itemOpen)
            leaveFromPage();
        else
            Qt.callLater(launch.settle);
    }

    // Tells the page of the first boot that shows from its others.
    function firstBootPage(): string {
        if (shell.profilesPlace === Shell.AtProfilePicture)
            return "pictures";
        if (shell.firstBootHelp)
            return "help";
        if (shell.zoneRegion >= 0)
            return shell.zoneCity < 0 ? "regions" : "cities";
        return `step ${shell.firstBootStep}`;
    }

    // The primary hint on a game.
    function playHint(game) {
        return {
            button: HintBar.Accept,
            label: game === shell.suspendedGame ? qsTr("Resume") : shell.titleIsApp(game) ? qsTr("Open") : qsTr("Play")
        };
    }

    ready: recent.ready

    // The focus moves otherwise in the layout of a narrow screen, and the two
    // screens of a game are stacked by default on a portrait one.
    function reportLayout() {
        shell.setNarrow(metrics.narrow);
        shell.setPortrait(portrait);
    }

    Metrics {
        id: metrics

        viewWidth: root.width
        viewHeight: root.height
        panelHeight: root.panelHeight
        uiScale: root.shell.uiScale
        // Once the width and the height are both in.
        onNarrowChanged: Qt.callLater(root.reportLayout)
    }

    Connections {
        target: root.shell

        function onElementPressed() {
            Motion.pressed();
        }
    }

    Binding {
        target: WallClock
        property: "timeZone"
        value: root.shell.timeZone
        when: root.shell.timeZone !== ""
    }

    Binding {
        target: WallClock
        property: "hourCycle"
        value: root.shell.twelveHour ? WallClock.TwelveHour : WallClock.TwentyFourHour
    }

    // A dialog or a menu over the page, made as it opens, and kept until it has faded out.
    component Layer: Loader {
        id: layer

        required property bool open

        function settle() {
            if (open)
                active = true;
            else if (!item?.visible)
                active = false;
        }

        anchors.fill: parent
        // What it holds says which of two is over the other.
        z: item?.z ?? 0
        active: false
        onOpenChanged: settle()
        Component.onCompleted: settle()

        Connections {
            target: layer.item

            function onVisibleChanged() {
                layer.settle();
            }
        }
    }

    Pages {
        anchors.fill: parent
        page: root.page

        Item {
            anchors.fill: parent
            visible: !root.shell.textEntry.open

            RecentView {
                id: recent

                anchors.fill: parent
                shell: root.shell
                metrics: metrics
                active: root.takesFocus && root.recentOpen && root.shell.systemFocus !== Shell.ProfileButton
                takesTouch: root.takesFocus && root.recentOpen
                finger: root.finger
                showsFocus: root.showsFocus
                away: launch.away
                visible: root.recentOpen
            }

            LibraryView {
                id: library

                anchors.fill: parent
                shell: root.shell
                metrics: metrics
                hintsLeft: hintBar.x
                active: root.takesFocus && root.libraryOpen
                finger: root.finger
                showsFocus: root.showsFocus
                away: launch.away
                visible: root.libraryOpen
            }

            Loader {
                id: settings

                readonly property SettingsView view: item as SettingsView

                anchors.fill: parent
                active: root.shell.settingsOpen

                sourceComponent: SettingsView {
                    shell: root.shell
                    metrics: metrics
                    active: root.takesFocus && root.settingsOpen
                    titleWidth: title.implicitWidth
                    showsFocus: root.showsFocus
                    visible: root.settingsOpen
                }
            }

            Loader {
                id: resetStage

                readonly property FactoryResetStage view: item as FactoryResetStage

                anchors.fill: parent
                active: root.resetOpen

                sourceComponent: FactoryResetStage {
                    shell: root.shell
                    metrics: metrics
                    active: root.takesFocus && root.resetOpen
                    showsFocus: root.showsFocus
                }
            }

            Loader {
                id: updateStage

                readonly property UpdateStage view: item as UpdateStage

                anchors.fill: parent
                active: root.updateOpen

                sourceComponent: UpdateStage {
                    shell: root.shell
                    metrics: metrics
                    active: root.takesFocus && root.updateOpen
                    showsFocus: root.showsFocus
                }
            }

            Loader {
                id: pairingStage

                readonly property PairingStage view: item as PairingStage

                anchors.fill: parent
                active: root.pairingOpen

                sourceComponent: PairingStage {
                    shell: root.shell
                    metrics: metrics
                    active: root.takesFocus && root.pairingOpen
                    showsFocus: root.showsFocus
                }
            }

            Loader {
                id: playerOrderStage

                readonly property PlayerOrderStage view: item as PlayerOrderStage

                anchors.fill: parent
                active: root.playerOrderOpen

                sourceComponent: PlayerOrderStage {
                    shell: root.shell
                    metrics: metrics
                    active: root.takesFocus && root.playerOrderOpen
                    glyph: hintBar.glyph(HintBar.Accept)
                }
            }

            Loader {
                id: addDeviceStage

                readonly property AddDeviceStage view: item as AddDeviceStage

                anchors.fill: parent
                active: root.addingDeviceOpen

                sourceComponent: AddDeviceStage {
                    shell: root.shell
                    metrics: metrics
                    active: root.takesFocus && root.addingDeviceOpen
                    showsFocus: root.showsFocus && focusIndex >= 0
                }
            }

            Loader {
                id: firstBoot

                readonly property FirstBootView view: item as FirstBootView

                anchors.fill: parent
                active: root.shell.firstBootOpen

                sourceComponent: FirstBootView {
                    shell: root.shell
                    metrics: metrics
                    active: root.takesFocus && root.shell.firstBootOpen
                    showsFocus: root.showsFocus
                    confirmGlyph: hintBar.glyph(HintBar.Accept)
                }
            }

            Loader {
                id: installer

                readonly property InstallerView view: item as InstallerView

                anchors.fill: parent
                active: root.shell.installerOpen

                sourceComponent: InstallerView {
                    shell: root.shell
                    metrics: metrics
                    active: root.takesFocus && root.shell.installerOpen
                    showsFocus: root.showsFocus
                }
            }

            Loader {
                id: addView

                readonly property AddView view: item as AddView

                anchors.fill: parent
                active: root.shell.addOpen && !root.shell.transfersOpen && !root.shell.cataloguesOpen && !root.shell.elsewhereOpen

                sourceComponent: AddView {
                    shell: root.shell
                    metrics: metrics
                    active: root.takesFocus
                    showsFocus: root.showsFocus
                }
            }

            Loader {
                id: downloads

                readonly property DownloadsView view: item as DownloadsView

                anchors.fill: parent
                // What a row opens takes its place, and it is found where it was left.
                active: root.shell.transfersOpen
                visible: root.shell.addOpen && root.shell.transfersOpen

                sourceComponent: DownloadsView {
                    shell: root.shell
                    metrics: metrics
                    active: root.takesFocus && visible
                    showsFocus: root.showsFocus
                }
            }

            Loader {
                id: elsewhere

                readonly property ElsewhereView view: item as ElsewhereView

                anchors.fill: parent
                // As the downloads, which also open over it.
                active: root.shell.elsewhereKept
                visible: root.elsewhereOpen

                sourceComponent: ElsewhereView {
                    shell: root.shell
                    metrics: metrics
                    hintsLeft: hintBar.x
                    active: root.takesFocus && visible
                    showsFocus: root.showsFocus
                }
            }

            Loader {
                id: elsewherePage

                readonly property ElsewherePage view: item as ElsewherePage

                anchors.fill: parent
                active: root.elsewhereItemOpen

                sourceComponent: ElsewherePage {
                    shell: root.shell
                    metrics: metrics
                    active: root.takesFocus
                }
            }

            Loader {
                id: catalogues

                readonly property CataloguesView view: item as CataloguesView

                anchors.fill: parent
                // As the downloads.
                active: root.shell.cataloguesOpen
                visible: root.shell.addOpen && root.shell.cataloguesOpen

                sourceComponent: CataloguesView {
                    shell: root.shell
                    metrics: metrics
                    active: root.takesFocus && visible
                    showsFocus: root.showsFocus
                }
            }

            Loader {
                id: importView

                readonly property ImportView view: item as ImportView

                anchors.fill: parent
                active: root.shell.importOpen

                sourceComponent: ImportView {
                    shell: root.shell
                    metrics: metrics
                    active: root.takesFocus && root.shell.importOpen
                    showsFocus: root.showsFocus
                }
            }

            Loader {
                id: profiles

                readonly property ProfilesView view: item as ProfilesView

                anchors.fill: parent
                active: root.shell.profilesOpen

                sourceComponent: ProfilesView {
                    shell: root.shell
                    metrics: metrics
                    active: root.takesFocus && root.shell.profilesOpen
                    showsFocus: root.showsFocus
                }
            }

            Loader {
                id: allAchievements

                readonly property AllAchievements view: item as AllAchievements

                anchors.fill: parent
                active: root.shell.achievementsOpen
                visible: root.allAchievementsOpen

                sourceComponent: AllAchievements {
                    shell: root.shell
                    metrics: metrics
                    active: root.takesFocus && root.allAchievementsOpen
                    showsFocus: root.showsFocus && holdsFocus
                }
            }

            Loader {
                id: achievementList

                readonly property AchievementsPage view: item as AchievementsPage

                anchors.fill: parent
                active: root.shell.achievementListOpen

                sourceComponent: AchievementsPage {
                    shell: root.shell
                    metrics: metrics
                    active: root.shell.achievementListOpen && !root.layered && !root.shell.textEntry.open
                }
            }

            Loader {
                id: gamePage

                readonly property GamePage view: item as GamePage

                anchors.fill: parent
                active: root.shell.optionsOpen || root.itemShows
                visible: root.itemShows
                onLoaded: {
                    if (root.itemOpen)
                        root.leaveFromPage();
                }

                sourceComponent: GamePage {
                    shell: root.shell
                    metrics: metrics
                    away: launch.away
                    active: root.itemOpen && !root.layered && !root.shell.textEntry.open
                }
            }

            Loader {
                id: earlierSaves

                readonly property EarlierSaves view: item as EarlierSaves

                anchors.fill: parent
                active: root.shell.earlierSavesOpen

                sourceComponent: EarlierSaves {
                    shell: root.shell
                    metrics: metrics
                    active: root.shell.earlierSavesOpen && !root.layered && !root.shell.textEntry.open
                }
            }

            Loader {
                id: additions

                readonly property GameAdditions view: item as GameAdditions

                anchors.fill: parent
                active: root.shell.additionsOpen

                sourceComponent: GameAdditions {
                    shell: root.shell
                    metrics: metrics
                    active: root.shell.additionsOpen && !root.layered && !root.shell.textEntry.open
                }
            }

            Loader {
                id: gameButtons

                readonly property GameButtons view: item as GameButtons

                anchors.fill: parent
                active: root.shell.buttonsOpen

                sourceComponent: GameButtons {
                    shell: root.shell
                    metrics: metrics
                    active: root.shell.buttonsOpen && !root.shell.choosingButton && !root.layered && !root.shell.textEntry.open
                }
            }

            StatusBar {
                metrics: metrics
                shell: root.shell
                showsTime: root.recentOpen || (profiles.view?.atStart ?? false)
                overPicture: root.recentOpen ? recent.overPicture : (profiles.view?.overPicture ?? false)

                ProfileButton {
                    visible: root.recentOpen
                    shell: root.shell
                    metrics: metrics
                    active: root.takesFocus && root.recentOpen
                    showsFocus: root.showsFocus
                }

                ControllerStatus {
                    visible: metrics.narrow && root.recentOpen && root.shell.players.length > 1 && root.shell.systemFocus !== Shell.ProfileButton
                    metrics: metrics
                    players: root.shell.players
                }

                DisplayModeIcon {
                    visible: metrics.narrow && root.recentOpen && mode !== Shell.NoChoice
                    metrics: metrics
                    mode: root.shell.displayMode
                }

                UiText {
                    id: title

                    visible: !(metrics.narrow && (root.picturesOpen || root.libraryOpen && root.shell.libraryTabs.length > 1 || root.elsewhereOpen && elsewhere.view?.hasGames)) && !(root.settingsOpen && !settings.view?.titleShows) && !root.itemShows && !root.shell.additionsOpen && !root.recentOpen && !root.stageOpen && (!root.shell.addOpen || root.elsewhereOpen) && !root.shell.importOpen && (!root.setupOpen || root.picturesOpen)
                    metrics: metrics
                    textStyle: UiText.Title
                    width: Math.min(implicitWidth, root.width - 2 * metrics.marginX)
                    elide: Text.ElideRight
                    text: {
                        if (root.elsewhereOpen)
                            return Strings.allMyGames;
                        if (root.picturesOpen)
                            return Strings.choosePicture;
                        if (root.shell.profilesOpen)
                            return profiles.view?.title ?? "";
                        if (root.shell.buttonsOpen)
                            //: Where the buttons of a game are on the controller.
                            return qsTr("Buttons");
                        if (root.shell.earlierSavesOpen)
                            return Strings.earlierSaves;
                        if (root.shell.achievementsOpen || root.shell.achievementListOpen)
                            return Strings.achievements;
                        if (root.shell.settingsOpen)
                            return metrics.narrow && settings.view?.inControllerTest ? Strings.testButtons : qsTr("Settings");
                        return Strings.library;
                    }
                }

                UiText {
                    anchors.verticalCenter: parent.verticalCenter
                    visible: root.libraryOpen && !(metrics.narrow && root.shell.libraryTabs.length > 1) || root.elsewhereOpen && elsewhere.view?.hasGames && !metrics.narrow || root.allAchievementsOpen || root.shell.achievementListOpen
                    metrics: metrics
                    textStyle: UiText.Label
                    color: Tokens.textTertiary
                    text: {
                        if (root.shell.achievementListOpen)
                            return achievementList.view?.aside ?? "";
                        if (root.allAchievementsOpen)
                            return allAchievements.view?.aside ?? "";
                        if (root.elsewhereOpen) {
                            const count = root.shell.elsewhereGames.length;
                            return elsewhere.view?.showsRows || !root.shell.elsewhereFiltered ? Strings.gameCount(count) : Strings.filteredCount(root.shell.elsewhereOrder.length, count);
                        }
                        const total = root.shell.libraryTotal;
                        if (root.shell.libraryTab === Shell.AppsTab)
                            return Strings.titleCount(0, total);
                        if (root.shell.libraryFiltered && root.shell.sortingOffered)
                            return Strings.filteredCount(root.shell.libraryOrder.length, total);
                        return Strings.gameCount(total);
                    }
                }
            }

            Row {
                // The system buttons take their place on a narrow screen.
                visible: root.recentOpen && !metrics.narrow
                anchors.left: parent.left
                anchors.leftMargin: metrics.marginX
                anchors.bottom: parent.bottom
                anchors.bottomMargin: metrics.marginBottom
                spacing: metrics.space5

                ControllerStatus {
                    visible: root.shell.players.length > 0
                    metrics: metrics
                    players: root.shell.players
                }

                DisplayModeIcon {
                    metrics: metrics
                    mode: root.shell.displayMode
                }
            }

            HintBar {
                id: hintBar

                visible: root.takesFocus || [gamePage, additions, gameButtons, earlierSaves, achievementList].some(page => page.item?.active)
                anchors.right: parent.right
                anchors.rightMargin: metrics.marginX
                metrics: metrics
                buttonLabels: root.shell.buttonLabels
                confirmsRight: root.shell.confirmsRight
                takesTouch: root.libraryOpen
                onBackTapped: finger => root.shell.touchBack(finger)
                hints: {
                    const open = {
                        button: HintBar.Accept,
                        label: qsTr("Open")
                    };
                    const back = {
                        button: HintBar.Back,
                        label: qsTr("Back")
                    };
                    if (root.shell.firstBootOpen)
                        return firstBoot.view?.hints ?? [];
                    if (root.shell.installerOpen)
                        return installer.view?.hints ?? [];
                    const options = {
                        button: HintBar.Menu,
                        //: What a button does: opens the options of the focused game.
                        label: qsTr("Options")
                    };
                    if (root.shell.additionsOpen)
                        return additions.view?.hints ?? [];
                    if (root.shell.buttonsOpen)
                        return gameButtons.view?.hints ?? [];
                    if (root.shell.earlierSavesOpen)
                        return earlierSaves.view?.hints ?? [];
                    if (root.shell.achievementListOpen)
                        return achievementList.view?.hints ?? [];
                    if (root.itemOpen)
                        return gamePage.view?.hints ?? [];
                    if (root.pairingOpen)
                        return pairingStage.view?.hints ?? [];
                    if (root.playerOrderOpen)
                        return playerOrderStage.view?.hints ?? [];
                    if (root.addingDeviceOpen)
                        return addDeviceStage.view?.hints ?? [];
                    if (root.stageOpen)
                        return (root.updateOpen ? updateStage.view : resetStage.view)?.hints ?? [];
                    if (root.settingsOpen)
                        return settings.view?.hints ?? [];
                    if (root.shell.addOpen)
                        return (root.shell.cataloguesOpen ? catalogues.view : root.shell.transfersOpen ? downloads.view : root.elsewhereItemOpen ? elsewherePage.view : root.elsewhereOpen ? elsewhere.view : addView.view)?.hints ?? [];
                    if (root.shell.importOpen)
                        return importView.view?.hints ?? [];
                    if (root.shell.profilesOpen)
                        return profiles.view?.hints ?? [];
                    if (root.shell.achievementsOpen)
                        return allAchievements.view?.hints ?? [];
                    if (root.shell.libraryOpen) {
                        const game = root.shell.libraryGame;
                        return game < 0 ? [back] : metrics.narrow ? [options, root.playHint(game)] : [options, back, root.playHint(game)];
                    }
                    if (recent.inSystemRow)
                        return metrics.narrow ? [open] : [back, open];
                    if (recent.focusedGame >= 0)
                        return [options, root.playHint(recent.focusedGame)];
                    return recent.libraryFocused || recent.focusedComing !== null ? [open] : [];
                }
            }

            SortingPanel {
                anchors.fill: parent
                shell: root.shell
                metrics: metrics
                showsFocus: !root.layered
            }

            TransferOptions {
                anchors.fill: parent
                shell: root.shell
                metrics: metrics
                open: root.shell.transferOptionsOpen
                showsFocus: !root.layered
            }
        }

        // Kept once used: laying out its keys again would hold up each entry.
        Loader {
            property bool used: false

            anchors.fill: parent
            active: root.shell.textEntry.open || used
            onLoaded: used = true

            sourceComponent: TextEntryScreen {
                shell: root.shell
                metrics: metrics
                active: !root.layered
            }
        }
    }

    LaunchCover {
        id: launch

        // Whether the game came to the front, whatever is over it since.
        property bool shown: false
        // The cover of the page that is open, or that the game is launched from until
        // the black hides it.
        property Item leaving: null

        function settle() {
            if (!root.itemOpen && (launched < 0 || covers))
                leaving = null;
        }

        anchors.fill: parent
        metrics: metrics
        launched: root.shell.launchedGame
        inFront: shown && launched >= 0
        onLaunchedChanged: Qt.callLater(settle)
        onCoversChanged: settle()
        // A page over home may still be there when the game that it launches is told.
        tileOf: game => leaving ?? (root.shell.libraryOpen ? library : recent).tileOf(game)

        GameTile {
            anchors.fill: parent
            metrics: metrics
            color: Tokens.bgTile
            name: launch.game >= 0 ? root.shell.titleName(launch.game) : ""
            cover: launch.game >= 0 ? root.shell.titleCover(launch.game) : ""
            paused: launch.launched < 0 && launch.game === root.shell.suspendedGame
            spinner: launch.game >= 0 && launch.game === root.shell.spinnerGame

            FocusRing {
                visible: (launch.tile?.focused ?? false) && !root.shell.focusHidden
                opacity: 1 - launch.level
                metrics: metrics
                targetRadius: parent.radius
            }
        }
    }

    LongLaunch {
        anchors.horizontalCenter: parent.horizontalCenter
        y: (parent.height + metrics.launchCover) / 2 + metrics.space4
        width: Math.min(implicitWidth, parent.width - 2 * metrics.marginX)
        metrics: metrics
        shown: root.shell.launchIsLong
    }

    Connections {
        target: root.shell

        function onScreenChanged() {
            if (root.shell.screen === Shell.Playing)
                launch.shown = true;
            else if (root.shell.launchedGame < 0)
                launch.shown = false;
        }
    }

    HintBar {
        visible: root.shell.launchCancellable
        anchors.right: parent.right
        anchors.rightMargin: metrics.marginX
        metrics: metrics
        color: Tokens.textOverScrim
        buttonLabels: root.shell.buttonLabels
        confirmsRight: root.shell.confirmsRight
        takesTouch: true
        onBackTapped: finger => root.shell.touchBack(finger)
        hints: [
            {
                button: HintBar.Back,
                label: qsTr("Cancel")
            },
            ...(root.shell.startsWithoutSave ? [
                    {
                        button: HintBar.Accept,
                        //: What A does while a game waits for a save that comes from another console.
                        label: qsTr("Play without it")
                    }
                ] : [])
        ]
    }

    Layer {
        open: root.shell.homeDialog === Shell.SwitchDialog

        sourceComponent: ConfirmDialog {
            shell: root.shell
            metrics: metrics
            kind: Shell.SwitchDialog
            takesTouch: true
            dialog: root.shell.homeDialog
            focusIndex: root.shell.homeDialogFocus
            active: root.shell.screen === Shell.Home && !root.shell.systemLayerOpen
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.CloseDialog

        sourceComponent: ConfirmDialog {
            shell: root.shell
            metrics: metrics
            kind: Shell.CloseDialog
            dialog: root.shell.homeDialog
            focusIndex: root.shell.homeDialogFocus
            active: root.shell.screen === Shell.Home && !root.shell.systemLayerOpen
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.SwitchProfileDialog

        sourceComponent: ConfirmDialog {
            shell: root.shell
            metrics: metrics
            kind: Shell.SwitchProfileDialog
            dialog: root.shell.homeDialog
            focusIndex: root.shell.homeDialogFocus
            active: root.shell.screen === Shell.ProfilesScreen && !root.shell.systemLayerOpen
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.RemoveGameDialog

        sourceComponent: RemoveGameDialog {
            shell: root.shell
            metrics: metrics
            active: [Shell.Home, Shell.SettingsScreen].includes(root.shell.screen) && root.shell.powerFocus < 0 && root.shell.criticalFocus < 0
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.GoBackDialog

        sourceComponent: GoBackDialog {
            shell: root.shell
            metrics: metrics
            active: root.shell.screen === Shell.Home && !root.shell.systemLayerOpen
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.DeletePreviousDialog

        sourceComponent: DeletePreviousDialog {
            shell: root.shell
            metrics: metrics
            active: root.shell.screen === Shell.Home && !root.shell.systemLayerOpen
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.DeleteSaveDialog

        sourceComponent: DeleteSaveDialog {
            shell: root.shell
            metrics: metrics
            active: root.shell.screen === Shell.SettingsScreen && root.shell.powerFocus < 0 && root.shell.criticalFocus < 0
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.ForgetDriveDialog

        sourceComponent: ForgetDriveDialog {
            shell: root.shell
            metrics: metrics
            active: root.shell.screen === Shell.SettingsScreen && root.shell.powerFocus < 0 && root.shell.criticalFocus < 0
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.PrepareDriveDialog

        sourceComponent: PrepareDriveDialog {
            shell: root.shell
            metrics: metrics
            active: root.shell.screen === Shell.SettingsScreen && root.shell.powerFocus < 0 && root.shell.criticalFocus < 0
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.EngineDialog

        sourceComponent: EngineDialog {
            shell: root.shell
            metrics: metrics
            active: root.shell.screen === Shell.SettingsScreen && root.shell.powerFocus < 0 && root.shell.criticalFocus < 0
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.RemoveProfileDialog

        sourceComponent: RemoveProfileDialog {
            shell: root.shell
            metrics: metrics
            active: root.shell.screen === Shell.ProfilesScreen && !root.shell.systemLayerOpen
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.EraseActivityDialog

        sourceComponent: EraseActivityDialog {
            shell: root.shell
            metrics: metrics
            active: root.shell.screen === Shell.ProfilesScreen && !root.shell.systemLayerOpen
        }
    }

    Layer {
        open: root.shell.choosingButton

        sourceComponent: ChooseButtonDialog {
            shell: root.shell
            metrics: metrics
            active: !root.layered
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.RemoveTransferDialog

        sourceComponent: RemoveTransferDialog {
            shell: root.shell
            metrics: metrics
            active: root.shell.screen === Shell.AddScreen && root.shell.powerFocus < 0 && root.shell.criticalFocus < 0
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.AskingCatalogueDialog

        sourceComponent: AskingCatalogueDialog {
            shell: root.shell
            metrics: metrics
            active: root.shell.screen === Shell.AddScreen && root.shell.powerFocus < 0 && root.shell.criticalFocus < 0
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.AddCatalogueDialog

        sourceComponent: AddCatalogueDialog {
            shell: root.shell
            metrics: metrics
            active: root.shell.screen === Shell.AddScreen && root.shell.powerFocus < 0 && root.shell.criticalFocus < 0
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.NoCatalogueDialog

        sourceComponent: NoCatalogueDialog {
            shell: root.shell
            metrics: metrics
            active: root.shell.screen === Shell.AddScreen && root.shell.powerFocus < 0 && root.shell.criticalFocus < 0
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.CatalogueRefusedDialog

        sourceComponent: CatalogueRefusedDialog {
            shell: root.shell
            metrics: metrics
            active: root.shell.screen === Shell.AddScreen && root.shell.powerFocus < 0 && root.shell.criticalFocus < 0
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.RemoveCatalogueDialog

        sourceComponent: RemoveCatalogueDialog {
            shell: root.shell
            metrics: metrics
            active: root.shell.screen === Shell.AddScreen && root.shell.powerFocus < 0 && root.shell.criticalFocus < 0
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.ChooseSaveDialog

        sourceComponent: ChooseSaveDialog {
            shell: root.shell
            metrics: metrics
            active: root.shell.screen === Shell.Home && !root.shell.systemLayerOpen
        }
    }

    Layer {
        open: root.shell.elsewhereVersionsOpen

        sourceComponent: ChooseVersionDialog {
            shell: root.shell
            metrics: metrics
            active: root.shell.screen === Shell.AddScreen && !root.shell.systemLayerOpen
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.SendGameDialog

        sourceComponent: SendGameDialog {
            shell: root.shell
            metrics: metrics
            active: root.shell.screen === Shell.Home && !root.shell.systemLayerOpen
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.TakeGameDialog

        sourceComponent: TakeGameDialog {
            shell: root.shell
            metrics: metrics
            active: root.shell.screen === Shell.Home && !root.shell.systemLayerOpen
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.ReturnToSaveDialog

        sourceComponent: ReturnToSaveDialog {
            shell: root.shell
            metrics: metrics
            active: root.shell.screen === Shell.Home && !root.shell.systemLayerOpen
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.WentFurtherDialog

        sourceComponent: WentFurtherDialog {
            shell: root.shell
            metrics: metrics
            active: root.shell.screen === Shell.Home && !root.shell.systemLayerOpen
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.OpenInstallerDialog

        sourceComponent: OpenInstallerDialog {
            shell: root.shell
            metrics: metrics
            active: root.shell.screen === Shell.AddScreen && root.shell.powerFocus < 0 && root.shell.criticalFocus < 0
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.ReplaceProgramDialog

        sourceComponent: ReplaceProgramDialog {
            shell: root.shell
            metrics: metrics
            active: root.shell.screen === Shell.ImportScreen && root.shell.powerFocus < 0 && root.shell.criticalFocus < 0
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.StopImportDialog

        sourceComponent: StopImportDialog {
            shell: root.shell
            metrics: metrics
            active: root.shell.screen === Shell.ImportScreen && !root.shell.systemLayerOpen
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.EraseDialog

        sourceComponent: ResetDialog {
            shell: root.shell
            metrics: metrics
            dialog: root.shell.homeDialog
            focusIndex: root.shell.homeDialogFocus
            active: root.shell.screen === Shell.SettingsScreen && !root.shell.systemLayerOpen
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.InstallDialog

        sourceComponent: InstallDialog {
            shell: root.shell
            metrics: metrics
            disk: installer.view?.chosenDisk ?? ""
            active: root.shell.screen === Shell.InstallerScreen && !root.shell.systemLayerOpen
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.ForgetNetworkDialog

        sourceComponent: ForgetNetworkDialog {
            shell: root.shell
            metrics: metrics
            network: settings.view?.network ?? null
            active: root.shell.screen === Shell.SettingsScreen && !root.shell.systemLayerOpen
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.JoiningDialog

        sourceComponent: JoinDialog {
            shell: root.shell
            metrics: metrics
            active: root.shell.screen === Shell.SettingsScreen && !root.shell.systemLayerOpen
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.JoinFailedDialog

        sourceComponent: JoinFailedDialog {
            shell: root.shell
            metrics: metrics
            active: root.shell.screen === Shell.SettingsScreen && !root.shell.systemLayerOpen
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.ForgetDeviceDialog

        sourceComponent: ForgetDeviceDialog {
            shell: root.shell
            metrics: metrics
            device: settings.view?.device ?? null
            active: root.shell.screen === Shell.SettingsScreen && !root.shell.systemLayerOpen
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.RemoveDeviceDialog

        sourceComponent: RemoveDeviceDialog {
            shell: root.shell
            metrics: metrics
            active: root.shell.screen === Shell.SettingsScreen && !root.shell.systemLayerOpen
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.LeaveDevicesDialog

        sourceComponent: LeaveDevicesDialog {
            shell: root.shell
            metrics: metrics
            active: root.shell.screen === Shell.SettingsScreen && !root.shell.systemLayerOpen
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.CompareCodeDialog

        sourceComponent: CompareCodeDialog {
            shell: root.shell
            metrics: metrics
            active: root.shell.screen === Shell.SettingsScreen && !root.shell.systemLayerOpen
        }
    }

    Layer {
        open: root.shell.homeDialog === Shell.TypeCodeDialog

        sourceComponent: TypeCodeDialog {
            shell: root.shell
            metrics: metrics
            active: root.shell.screen === Shell.SettingsScreen && !root.shell.systemLayerOpen
        }
    }

    Layer {
        open: root.shell.criticalFocus >= 0

        sourceComponent: CriticalBattery {
            shell: root.shell
            metrics: metrics
            here: root.shell.screen !== Shell.QuickAccess && !root.shell.layersOverGame && !root.shell.noControllerOpen
        }
    }

    Layer {
        open: root.shell.powerFocus >= 0

        sourceComponent: PowerMenu {
            shell: root.shell
            metrics: metrics
            here: root.shell.screen !== Shell.QuickAccess && !root.shell.layersOverGame
        }
    }
}

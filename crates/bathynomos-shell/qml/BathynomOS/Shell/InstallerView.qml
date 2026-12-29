pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// The installer: the language, the internal drive to erase, then the
// installation.
Item {
    id: root

    required property ShellController shell
    required property Metrics metrics
    // Whether the focused element is drawn focused.
    required property bool showsFocus
    // Whether the screen has the focus, and its edges answer.
    property bool active: false

    readonly property string chosenDisk: {
        const disk = shell.installerDisks[shell.installerChosen];
        return disk ? diskName(disk) : "";
    }
    readonly property var hints: {
        if (shell.requestPending)
            return [];
        const back = {
            button: HintBar.Back,
            label: qsTr("Back")
        };
        const accept = label => ({
                    button: HintBar.Accept,
                    label: label
                });
        const focus = shell.installerFocus;
        switch (shell.installerStep) {
        case Shell.InstallerLanguage:
            return [accept(qsTr("Choose"))];
        case Shell.InstallerDisk:
            return [back, accept(focus < shell.installerDisks.length ? qsTr("Choose") : qsTr("Install"))];
        case Shell.InstallerNoDisk:
            return [back, accept(qsTr("Power off"))];
        case Shell.InstallerDone:
            return [accept(qsTr("Power off"))];
        case Shell.InstallerFailed:
            return [back, accept(focus === 0 ? qsTr("Try again") : qsTr("Power off"))];
        default:
            return [];
        }
    }

    function modelName(disk) {
        return disk.model || qsTr("Internal storage");
    }

    function diskName(disk) {
        return modelName(disk) + " · " + Strings.size(disk.size);
    }

    component Stage: StageTemplate {
        id: stage

        required property int stage

        anchors.fill: parent
        shell: root.shell
        metrics: root.metrics
        active: root.active && root.shell.installerStep === stage.stage
        visible: root.shell.installerStep === stage.stage
    }

    component Buttons: ButtonStack {
        required property int stage
        // The focus of the first one.
        property int firstFocus: 0

        x: root.metrics.stageControlInset
        width: parent.width - 2 * x
        metrics: root.metrics
        focusIndex: root.showsFocus && root.shell.installerStep === stage ? root.shell.installerFocus - firstFocus : -1
        held: root.shell.requestPending
    }

    // The buttons of which the first starts the installation.
    component InstallButtons: Buttons {
        firstHeld: root.shell.installationNeedsCharger
        reason: firstHeld ? qsTr("Connect the charger to install.") : ""
    }

    Stage {
        stage: Shell.InstallerLanguage
        step: 1
        title: qsTr("Language")
        body: qsTr("Choose the language of the console.")

        ChoiceList {
            y: root.metrics.stageControlY(parent.height, height)
            width: parent.width
            maxHeight: parent.height
            metrics: root.metrics
            showsFocus: root.showsFocus
            focusIndex: root.shell.installerStep === Shell.InstallerLanguage ? root.shell.installerFocus : -1
            rows: root.shell.languages.map(name => ({
                        text: name
                    }))
        }
    }

    Stage {
        stage: Shell.InstallerDisk
        step: 2
        title: qsTr("Install BathynomOS")
        body: qsTr("BathynomOS will be installed on this console's internal storage. Everything on it will be erased, including any other system.")

        Column {
            id: diskChoice

            y: root.metrics.stageControlY(parent.height, height)
            width: parent.width
            spacing: root.metrics.space5

            ChoiceList {
                id: disks

                width: parent.width
                maxHeight: diskChoice.parent.height - install.height - parent.spacing
                metrics: root.metrics
                showsFocus: root.showsFocus
                focusIndex: root.shell.installerStep === Shell.InstallerDisk && root.shell.installerFocus < rows.length ? root.shell.installerFocus : -1
                // The only drive is not a choice.
                checkColor: rows.length > 1 ? Tokens.textPrimary : Tokens.textSecondary
                rows: root.shell.installerDisks.map((disk, i) => ({
                            icon: "hard-drive",
                            text: root.modelName(disk),
                            value: Strings.size(disk.size),
                            checked: i === root.shell.installerChosen
                        }))
            }

            InstallButtons {
                id: install

                stage: Shell.InstallerDisk
                //: The button that installs the system.
                labels: [qsTr("Install")]
                firstFocus: disks.rows.length
            }
        }
    }

    Stage {
        stage: Shell.InstallerNoDisk
        step: 2
        icon: "hard-drive"
        title: qsTr("Install BathynomOS")
        body: qsTr("No internal storage large enough was found. BathynomOS needs at least 32\u00a0GB.")

        Buttons {
            y: root.metrics.stageControlY(parent.height, height)
            stage: Shell.InstallerNoDisk
            labels: [qsTr("Power off")]
        }
    }

    Stage {
        stage: Shell.InstallerWriting
        step: 2
        title: qsTr("Installing")
        body: qsTr("Keep the USB drive connected and the console turned on.")

        Column {
            x: root.metrics.stageControlInset
            y: root.metrics.stageControlY(parent.height, height)
            width: parent.width - 2 * x
            spacing: root.metrics.space3

            ProgressBar {
                width: parent.width
                metrics: root.metrics
                share: root.shell.installerPercent / 100
            }

            UiText {
                metrics: root.metrics
                textStyle: UiText.Label
                color: Tokens.textSecondary
                font.features: {
                    "tnum": 1
                }
                text: Strings.percent(root.shell.installerPercent)
            }
        }
    }

    Stage {
        stage: Shell.InstallerDone
        step: 3
        title: qsTr("Installation complete")
        body: qsTr("Power off the console, remove the USB drive, then turn the console on.")

        Buttons {
            y: root.metrics.stageControlY(parent.height, height)
            stage: Shell.InstallerDone
            labels: [qsTr("Power off")]
        }
    }

    Stage {
        stage: Shell.InstallerFailed
        step: 2
        icon: "hard-drive"
        title: qsTr("Installation failed")
        body: qsTr("The system couldn't be copied. The USB drive or the internal storage may be damaged.")

        InstallButtons {
            y: root.metrics.stageControlY(parent.height, height)
            stage: Shell.InstallerFailed
            labels: [qsTr("Try again"), qsTr("Power off")]
        }
    }
}

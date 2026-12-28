import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// An entry of the page of the downloads: its cover, its title, its state and, once
// something came, how much of it is done.
RowFrame {
    id: root

    // As `ShellController.transfers` has it.
    required property var transfer
    // The name of its group, over the first row of one.
    property string header: ""
    readonly property bool finished: transfer.group === Shell.FinishedGroup
    readonly property bool installs: transfer.state === Shell.TransferInstalling || transfer.state === Shell.TransferOpening
    // Whether the bar shows.
    readonly property bool begun: !finished && (installs || transfer.copied > 0 || transfer.group === Shell.CurrentGroup)

    leadingWidth: metrics.rowArt
    textHeight: metrics.bodyLine + metrics.captionLine + (begun ? metrics.space2 + metrics.sliderTrack : 0)
    headerHeight: header !== "" ? metrics.captionLine + metrics.space2 : 0

    // Its state and its size; while it comes, its speed and the time left. A
    // download is told by its speed alone, once that is known. Where both do not
    // fit, the text falls back to the first one, after the separator that Qt gives
    // the lengths of a text.
    function status(): string {
        const state = Strings.transferState(transfer);
        if (transfer.group === Shell.NeedsPlayerGroup || installs)
            return state;
        if (transfer.group !== Shell.CurrentGroup)
            //: The state of a download, such as "Waiting", and its size.
            return qsTr("%1 · %2").arg(state).arg(Strings.size(transfer.total)) + "\u009C" + state;
        const speed = transfer.speed >= 0 && !transfer.fromDrive && !transfer.moves ? Strings.speed(transfer.speed) : state;
        if (transfer.remaining < 0)
            return speed;
        //: The speed of a download, "Copying" or "Moving", and the time left, such as "About 6 min".
        return qsTr("%1 · %2", "speed and time left").arg(speed).arg(Strings.timeLeft(transfer.remaining)) + "\u009C" + speed;
    }

    UiText {
        visible: root.header !== ""
        x: root.metrics.rowPadding
        y: -root.headerHeight
        metrics: root.metrics
        textStyle: UiText.Caption
        color: Tokens.textTertiary
        text: root.header
    }

    GameTile {
        x: root.metrics.rowPadding
        anchors.verticalCenter: parent.verticalCenter
        width: root.metrics.rowArt
        height: width
        radius: root.metrics.radiusSmall
        metrics: root.metrics
        name: title.text
        cover: root.transfer.cover
        coverSize: width
        showsTitle: false
    }

    Item {
        anchors.verticalCenter: parent.verticalCenter
        x: root.contentX
        width: root.width - x - root.metrics.rowPadding
        height: root.textHeight

        UiText {
            id: title

            anchors.left: parent.left
            anchors.right: percent.left
            anchors.rightMargin: root.metrics.space4
            metrics: root.metrics
            elide: Text.ElideRight
            color: root.tint
            text: Strings.transferTitle(root.transfer)
        }

        UiText {
            id: percent

            anchors.right: parent.right
            metrics: root.metrics
            color: root.focused ? root.tint : Tokens.textSecondary
            font.features: {
                "tnum": 1
            }
            text: root.begun && !root.installs ? Strings.share(root.transfer.copied, root.transfer.total) : ""
        }

        UiText {
            y: root.metrics.bodyLine
            width: parent.width
            metrics: root.metrics
            textStyle: UiText.Caption
            color: root.transfer.group === Shell.NeedsPlayerGroup ? Tokens.warning : Tokens.textSecondary
            elide: Text.ElideRight
            font.features: {
                "tnum": 1
            }
            text: root.status()
        }

        ProgressBar {
            visible: root.begun
            anchors.bottom: parent.bottom
            width: parent.width
            height: root.metrics.sliderTrack
            metrics: root.metrics
            reducedMotion: Motion.reduced
            held: root.transfer.state === Shell.TransferPaused
            share: root.installs ? -1 : root.transfer.copied / Math.max(1, root.transfer.total)
        }
    }
}

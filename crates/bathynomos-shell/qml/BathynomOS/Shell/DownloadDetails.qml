import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// What the page of the downloads tells of the focused one. Where the interface is
// large, the cover then the graph give their room to the texts.
Column {
    id: root

    required property ShellController shell
    required property Metrics metrics
    // As `ShellController.transfers` has it.
    required property var transfer
    // Bytes a second over the last minute.
    required property var speeds
    readonly property bool finished: transfer.group === Shell.FinishedGroup
    readonly property bool needsPlayer: transfer.group === Shell.NeedsPlayerGroup
    readonly property bool installs: transfer.state === Shell.TransferInstalling || transfer.state === Shell.TransferOpening
    readonly property bool copies: transfer.state === Shell.TransferCopying
    readonly property bool roomy: height >= 3.5 * metrics.libraryTile

    spacing: metrics.space5

    Row {
        id: head

        width: parent.width
        spacing: root.metrics.space5

        GameTile {
            id: art

            width: root.roomy ? root.metrics.libraryTile : root.metrics.libraryTile / 2
            height: width
            metrics: root.metrics
            name: Strings.transferTitle(root.transfer)
            cover: root.transfer.cover
            showsTitle: false
        }

        Column {
            anchors.verticalCenter: parent.verticalCenter
            width: parent.width - art.width - parent.spacing
            spacing: root.metrics.space2

            UiText {
                width: parent.width
                metrics: root.metrics
                textStyle: UiText.Title
                wrapMode: Text.Wrap
                maximumLineCount: root.roomy ? 2 : 1
                elide: Text.ElideRight
                text: Strings.transferTitle(root.transfer)
            }

            UiText {
                visible: !root.finished
                width: parent.width
                metrics: root.metrics
                textStyle: UiText.Label
                color: Tokens.textSecondary
                elide: Text.ElideRight
                text: Strings.origin(root.shell, root.transfer)
            }
        }
    }

    Column {
        visible: root.needsPlayer
        width: parent.width
        spacing: root.metrics.space3

        Row {
            width: parent.width
            spacing: root.metrics.iconGap

            Icon {
                id: warning

                size: root.metrics.iconRow
                name: "warning"
                color: Tokens.warning
            }

            UiText {
                width: parent.width - warning.width - parent.spacing
                metrics: root.metrics
                wrapMode: Text.Wrap
                text: Strings.transferState(root.transfer)
            }
        }

        UiText {
            width: parent.width
            metrics: root.metrics
            textStyle: UiText.Label
            color: Tokens.textSecondary
            wrapMode: Text.Wrap
            text: Strings.transferHelp(root.transfer)
        }
    }

    Column {
        id: progress

        visible: !root.finished && !root.needsPlayer
        width: parent.width
        spacing: root.metrics.space3

        Item {
            width: parent.width
            height: root.metrics.headingLine

            UiText {
                id: done

                metrics: root.metrics
                textStyle: UiText.Heading
                font.features: {
                    "tnum": 1
                }
                text: root.installs ? Strings.transferState(root.transfer) : Strings.share(root.transfer.copied, root.transfer.total)
            }

            UiText {
                anchors.left: done.right
                anchors.leftMargin: root.metrics.space4
                anchors.right: parent.right
                anchors.bottom: parent.bottom
                horizontalAlignment: Text.AlignRight
                metrics: root.metrics
                textStyle: UiText.Label
                color: Tokens.textSecondary
                elide: Text.ElideRight
                text: {
                    if (root.installs)
                        return "";
                    if (!root.copies)
                        return Strings.transferState(root.transfer);
                    return root.transfer.remaining >= 0 ? Strings.timeLeft(root.transfer.remaining) : "";
                }
            }
        }

        ProgressBar {
            width: parent.width
            metrics: root.metrics
            held: root.transfer.state === Shell.TransferPaused
            reducedMotion: Motion.reduced
            share: root.installs ? -1 : root.transfer.copied / Math.max(1, root.transfer.total)
        }

        UiText {
            visible: text !== ""
            width: parent.width
            metrics: root.metrics
            textStyle: UiText.Label
            color: Tokens.textSecondary
            wrapMode: Text.Wrap
            text: Strings.transferHelp(root.transfer)
        }
    }

    Column {
        visible: root.copies
        width: parent.width
        spacing: root.metrics.space3

        Item {
            id: speed

            width: parent.width
            height: root.metrics.labelLine

            UiText {
                metrics: root.metrics
                textStyle: UiText.Label
                font.features: {
                    "tnum": 1
                }
                text: root.transfer.speed >= 0 ? Strings.speed(root.transfer.speed) : ""
            }

            UiText {
                anchors.right: parent.right
                metrics: root.metrics
                textStyle: UiText.Caption
                color: Tokens.textTertiary
                //: Over a graph of the speed of a download.
                text: qsTr("Last minute")
            }
        }

        SpeedGraph {
            visible: height >= root.metrics.speedGraph / 2
            width: parent.width
            height: Math.min(root.metrics.speedGraph, root.height - head.height - progress.height - speed.height - facts.height - 3 * root.spacing - parent.spacing)
            metrics: root.metrics
            samples: root.speeds
        }
    }

    Column {
        id: facts

        x: -root.metrics.rowPadding
        width: parent.width + 2 * root.metrics.rowPadding

        MenuRow {
            visible: !root.finished && root.transfer.copied > 0
            width: parent.width
            metrics: root.metrics
            cycles: false
            //: How much of a game was copied from a drive, or downloaded.
            text: root.transfer.fromDrive || root.transfer.moves ? qsTr("Copied") : qsTr("Downloaded")
            //: %1 is the size that is there, %2 that of the whole.
            value: qsTr("%1 of %2").arg(Strings.size(root.transfer.copied)).arg(Strings.size(root.transfer.total))
        }

        MenuRow {
            // The same as what is copied or downloaded, but for what is unpacked, which
            // a game that moves is not.
            visible: root.transfer.copied === 0 || !root.transfer.moves && root.transfer.room !== root.transfer.total
            width: parent.width
            metrics: root.metrics
            cycles: false
            text: root.transfer.moves ? qsTr("Size") : qsTr("Size on the console")
            value: Strings.size(root.transfer.room)
        }

        MenuRow {
            visible: root.transfer.state === Shell.TransferTooLarge && root.transfer.free >= 0
            width: parent.width
            metrics: root.metrics
            cycles: false
            text: qsTr("Free space")
            value: Strings.size(root.transfer.free)
        }
    }
}

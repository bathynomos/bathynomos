import QtQuick
import Hearth.Design
import Hearth.Shell

// A grid of square tiles under the status bar and the tabs, with the name of the focused one on
// the line of the hints (`docs/design/templates.md`, T2).
Item {
    id: root

    required property ShellController shell
    required property Metrics metrics
    // The left edge of the hints, whose line the name is on.
    required property real hintsLeft
    property alias model: grid.model
    property alias delegate: grid.delegate
    required property int focusIndex
    // The name of the focused tile.
    required property string name
    // What is told of it, after its name.
    property string facts: ""
    // Whether there are tabs above.
    required property bool tabbed
    // Whether the grid has the focus, and its edges answer.
    property bool active: false
    // Whether a finger moves the grid.
    property bool takesTouch: false
    // Of what stays behind a game that takes the screen.
    property real restOpacity: 1

    readonly property int count: grid.count
    readonly property int columns: metrics.libraryColumns(width)
    readonly property real tile: metrics.libraryTileWidth(width)
    readonly property real cellWidth: tile + metrics.libraryGap
    readonly property real cellHeight: tile + metrics.libraryGap
    // The focus ring stays inside the clipped grid, around a tile grown.
    readonly property real ringRoom: (metrics.focusGap + metrics.focusRingWidth) * Tokens.launchScale + tile * (Tokens.launchScale - 1) / 2
    // Where the first tile is.
    readonly property real contentTop: grid.y + ringRoom
    // The rows that show in full.
    readonly property int fullRows: Math.floor((grid.height - 2 * ringRoom + metrics.libraryGap) / cellHeight)

    // From the top of the first row to the bottom of the last, with the room
    // for their rings.
    readonly property real gridLength: Math.ceil(grid.count / columns) * cellHeight - metrics.libraryGap + 2 * ringRoom
    readonly property real lastScroll: Math.max(0, gridLength - grid.height)

    // A finger starts to move the grid; it left it, with the focused tile in full view or not.
    signal scrollStarted
    signal scrollEnded(bool showsFocused)

    // Whether the grid is the list that `finger` moves.
    function isMovedBy(finger: FirstFinger): bool {
        return finger.scrolls(grid);
    }

    // The focused row stays fully visible, with part of the next row
    // showing below it when there is one.
    function followFocus() {
        if (shell.focusHidden)
            return;
        const top = Math.floor(focusIndex / columns) * cellHeight;
        const bottom = top + tile + 2 * ringRoom;
        const peek = metrics.libraryGap + tile / 2;
        let target = grid.scroll;
        if (bottom + peek - target > grid.height)
            target = bottom + peek - grid.height;
        if (top - target < 0)
            target = top;
        grid.scroll = Math.min(target, lastScroll);
    }

    // Shows the letter that a jump reached, for a moment.
    function showLetter(letter: string) {
        jump.letter = letter;
        jumpEnd.restart();
    }

    // A tile added before the focused one may add a grid row.
    onLastScrollChanged: Qt.callLater(followFocus)
    onFocusIndexChanged: followFocus()

    Connections {
        target: root.shell

        // A press shows the focus again; a scroll that ends stays there.
        function onFocusHiddenChanged() {
            if (!root.shell.touchActs)
                root.followFocus();
        }
    }

    Connections {
        target: root.shell
        enabled: root.active

        function onBoundaryReached(direction) {
            nudge.play(direction);
        }

        function onLetterReached(letter) {
            root.showLetter(letter);
        }
    }

    GridView {
        id: grid

        property real scroll: 0
        readonly property real shownScroll: contentY + topMargin
        property bool scrolled: false

        // The finger moves the grid from where it is, and leaves it there.
        function keepScroll() {
            scrolled = true;
            scroll = shownScroll;
            scrolled = false;
        }

        y: (root.tabbed ? root.metrics.tabbedContentTop : root.metrics.marginTop + root.metrics.statusBarHeight + root.metrics.space6) - root.ringRoom
        height: root.metrics.contentBottom - y
        anchors.left: parent.left
        anchors.leftMargin: root.metrics.marginX - root.ringRoom
        width: root.columns * root.cellWidth + 2 * root.ringRoom
        leftMargin: root.ringRoom
        topMargin: root.ringRoom
        bottomMargin: root.ringRoom - root.metrics.libraryGap
        clip: true
        interactive: root.takesTouch
        boundsBehavior: Flickable.StopAtBounds
        onInteractiveChanged: if (!interactive)
            cancelFlick()
        onMovementStarted: {
            keepScroll();
            root.scrollStarted();
        }
        onMovementEnded: {
            keepScroll();
            const top = Math.floor(root.focusIndex / root.columns) * root.cellHeight;
            root.scrollEnded(top >= scroll && top + root.tile + 2 * root.ringRoom <= scroll + height);
        }
        cellWidth: root.cellWidth
        cellHeight: root.cellHeight
        currentIndex: root.focusIndex
        highlightFollowsCurrentItem: false
        contentY: scroll - topMargin
        transform: Nudge {
            id: nudge

            metrics: root.metrics
        }

        Behavior on scroll {
            enabled: !Motion.reduced && !grid.scrolled

            SpringAnimation {
                spring: Tokens.scrollSpring
                damping: Tokens.scrollDamping
            }
        }
    }

    Rectangle {
        anchors.bottom: grid.bottom
        width: parent.width
        height: root.metrics.hintFade
        visible: grid.shownScroll < root.lastScroll - 1
        gradient: Gradient {
            GradientStop {
                position: 0
                color: Qt.alpha(Tokens.bgBase, 0)
            }
            GradientStop {
                position: 1
                color: Tokens.bgBase
            }
        }
    }

    // The letter that a jump reached, for a moment over the grid.
    Item {
        id: jump

        property string letter: ""

        x: 0
        y: grid.y
        width: parent.width
        height: grid.height
        visible: jumpEnd.running

        Timer {
            id: jumpEnd

            interval: Tokens.jumpLetterDuration
        }

        Rectangle {
            anchors.fill: parent
            color: Qt.alpha(Tokens.bgBase, 0.4)
        }

        Rectangle {
            anchors.centerIn: parent
            width: root.metrics.jumpLetter
            height: width
            radius: root.metrics.radiusLarge
            color: Tokens.bgOverlay

            UiText {
                anchors.centerIn: parent
                metrics: root.metrics
                textStyle: UiText.Display
                text: jump.letter
            }
        }
    }

    ScrollIndicator {
        x: root.width - root.metrics.marginX + root.metrics.space4
        y: grid.y
        height: grid.height
        metrics: root.metrics
        total: root.gridLength
        shown: grid.height
        from: grid.shownScroll
    }

    Row {
        id: line

        readonly property real room: root.hintsLeft - root.metrics.space5 - x

        x: root.metrics.marginX
        y: root.height - root.metrics.marginBottom - (root.metrics.glyphSize + height) / 2
        spacing: root.metrics.space5
        opacity: root.restOpacity

        UiText {
            id: name

            width: Math.min(implicitWidth, line.room)
            metrics: root.metrics
            textStyle: UiText.Label
            elide: Text.ElideRight
            text: root.name
        }

        UiText {
            // A few words cut short tell nothing.
            visible: text !== "" && width >= Math.min(implicitWidth, root.metrics.glyphSize * 10)
            width: Math.min(implicitWidth, line.room - name.width - line.spacing)
            metrics: root.metrics
            textStyle: UiText.Label
            color: Tokens.textSecondary
            elide: Text.ElideRight
            text: root.facts
        }

        Behavior on opacity {
            NumberAnimation {
                duration: Tokens.durationSlow
                easing.type: Tokens.easingMove
            }
        }
    }
}

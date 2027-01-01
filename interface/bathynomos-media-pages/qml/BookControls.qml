pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Media

// Where the reader is in the book, and how it is shown, over its pages.
Item {
    id: root

    required property MediaSpace space
    required property Metrics metrics
    required property bool shown

    readonly property var view: space.book
    readonly property var buttons: Array.from(view.buttons ?? [])
    // Those that go elsewhere are at the left, and those that change the pages at the
    // right.
    readonly property int moving: buttons.filter(button => [MediaSpace.PreviousBook, MediaSpace.NextBook, MediaSpace.Return].includes(button)).length
    readonly property int focusIndex: view.focus ?? -1
    readonly property string accept: focusIndex < 0 ? qsTr("Read from here") : label(buttons[focusIndex])

    function label(button: int): string {
        switch (button) {
        case MediaSpace.PreviousBook:
            //: The book before this one.
            return qsTr("Previous book");
        case MediaSpace.NextBook:
            //: The book after this one.
            return qsTr("Next book");
        case MediaSpace.Return:
            //: Back to the page that the reader left for another. %1 is its number.
            return qsTr("Back to page %1").arg(Words.number(view.backPage + 1));
        case MediaSpace.DisplayOfPages:
            switch (view.display) {
            case MediaSpace.TwoPages:
                return qsTr("Two pages");
            case MediaSpace.FullWidth:
                //: One page as wide as the screen, read from its top to its bottom.
                return qsTr("Full width");
            case MediaSpace.OnePage:
                return qsTr("One page");
            default:
                //: The pages one under the other, as webtoons are read.
                return qsTr("Strip");
            }
        case MediaSpace.Direction:
            return view.rightToLeft ? qsTr("Right to left") : qsTr("Left to right");
        case MediaSpace.Shift:
            //: Changes which pages are side by side, by one page.
            return qsTr("Shift by one page");
        default:
            return "";
        }
    }

    function icon(button: int): string {
        switch (button) {
        case MediaSpace.PreviousBook:
            return "skip-back";
        case MediaSpace.NextBook:
            return "skip-forward";
        case MediaSpace.Return:
            return "arrow-counter-clockwise";
        case MediaSpace.DisplayOfPages:
            switch (view.display) {
            case MediaSpace.TwoPages:
                return "book-open";
            case MediaSpace.FullWidth:
                return "arrows-out-line-horizontal";
            case MediaSpace.OnePage:
                return "file";
            default:
                return "scroll";
            }
        case MediaSpace.Direction:
            return view.rightToLeft ? "arrow-left" : "arrow-right";
        default:
            return "swap";
        }
    }

    // The pages that are seen, or those that a finger looks for.
    function pages(): string {
        if (bar.sought < 0)
            return Words.pages((view.first ?? 0) + 1, (view.last ?? 0) + 1);
        const numbers = Array.from(space.spreadAt(bar.sought).pages ?? [], page => page.page + 1);
        return numbers.length > 0 ? Words.pages(Math.min(...numbers), Math.max(...numbers)) : "";
    }

    component Side: ActionRow {
        // The first of its buttons among all.
        property int start: 0
        property int count: 0

        metrics: root.metrics
        action: ""
        icon: ""
        room: (parent.width - root.metrics.space5) / 2
        others: root.buttons.slice(start, start + count).map(button => ({
                    icon: root.icon(button),
                    text: root.label(button)
                }))
        focusIndex: root.focusIndex < start || root.focusIndex >= start + count ? -1 : root.focusIndex - start + 1
        onChosen: index => root.space.choose(start + index - 1)
    }

    opacity: shown ? 1 : 0
    visible: opacity > 0
    enabled: shown

    Behavior on opacity {
        NumberAnimation {
            duration: Motion.reduced ? 0 : root.shown ? Tokens.durationBase : Tokens.durationLeave
        }
    }

    Rectangle {
        anchors.fill: parent
        gradient: Gradient {
            GradientStop {
                position: 0
                color: Qt.alpha(Tokens.bgBase, 0.3)
            }
            GradientStop {
                position: 0.6
                color: Qt.alpha(Tokens.bgBase, 0.85)
            }
            GradientStop {
                position: 1
                color: Tokens.bgBase
            }
        }
    }

    // A finger there does not touch the pages.
    MultiPointTouchArea {
        anchors.fill: parent
        anchors.topMargin: column.y
        mouseEnabled: false
    }

    Column {
        id: column

        x: root.metrics.marginX
        y: root.metrics.contentBottom - height - root.metrics.space3
        width: root.width - 2 * x
        spacing: root.metrics.space3

        SmallPages {
            id: small

            x: -column.x
            width: root.width
            visible: root.view.small === true
            space: root.space
            metrics: root.metrics
            focused: root.focusIndex < 0 && bar.sought < 0
            sought: bar.sought
        }

        Item {
            width: parent.width
            height: root.metrics.space2
        }

        UiText {
            width: parent.width
            metrics: root.metrics
            textStyle: UiText.Title
            elide: Text.ElideRight
            text: root.view.book?.by || Words.name(root.view.book)
        }

        UiText {
            width: parent.width
            visible: text !== ""
            metrics: root.metrics
            textStyle: UiText.Label
            color: Tokens.textSecondary
            elide: Text.ElideRight
            text: {
                const name = Words.name(root.view.book);
                return name === root.view.book?.by || !root.view.book?.by ? "" : name;
            }
        }

        SeekBar {
            id: bar

            width: parent.width
            metrics: root.metrics
            goesLeft: root.view.goesLeft === true
            value: root.view.spread ?? 0
            last: Math.max(1, (root.view.spreads ?? 1) - 1)
            mark: root.view.backSpread ?? -1
            focused: root.focusIndex < 0 && !small.visible
            onChosen: place => root.space.seekTo(place)
        }

        Item {
            width: parent.width
            height: seen.height

            UiText {
                id: seen

                metrics: root.metrics
                textStyle: UiText.Caption
                text: root.pages()
            }

            UiText {
                anchors.right: parent.right
                metrics: root.metrics
                textStyle: UiText.Caption
                //: How long a book is.
                text: qsTr("%Ln pages", "", root.view.pages ?? 0)
            }
        }

        Item {
            width: parent.width
            height: Math.max(moves.height, changes.height)

            Side {
                id: moves

                count: root.moving
            }

            Side {
                id: changes

                anchors.right: parent.right
                start: root.moving
                count: root.buttons.length - root.moving
            }
        }
    }
}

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
            if (view.backPage === undefined)
                //: Back to the place that the reader left for another.
                return qsTr("Go back");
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
        case MediaSpace.Contents:
            //: The chapters of a book.
            return qsTr("Contents");
        case MediaSpace.LookOfText:
            //: How the text of a novel looks.
            return qsTr("Text");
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
        case MediaSpace.Contents:
            return "list-bullets";
        case MediaSpace.LookOfText:
            return "text-aa";
        default:
            return "swap";
        }
    }

    // The pages that are seen, or those that a finger looks for.
    function pages(): string {
        if (bar.sought >= 0) {
            const at = space.pagesAt(bar.sought);
            return Words.pages(at.x + 1, at.y + 1);
        }
        // A novel has none until it is counted.
        if (view.first === undefined)
            return "";
        const seen = Words.pages(view.first + 1, view.last + 1);
        if (view.left === undefined)
            return seen;
        //: Of the chapter of a novel.
        const left = view.left === 0 ? qsTr("last page of the chapter") : qsTr("%Ln pages left in the chapter", "", view.left);
        //: %1 is "Page 12", and %2 "4 pages left in the chapter".
        return qsTr("%1 · %2").arg(seen).arg(left);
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
            // The words keep clear of those of a novel.
            GradientStop {
                position: (column.y + name.y) / root.height
                color: Qt.alpha(Tokens.bgBase, 0.93)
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
            id: name

            width: parent.width
            metrics: root.metrics
            textStyle: UiText.Title
            elide: Text.ElideRight
            text: !root.view.isText && root.view.book?.by || Words.name(root.view.book)
        }

        UiText {
            width: parent.width
            visible: text !== ""
            metrics: root.metrics
            textStyle: UiText.Label
            color: Tokens.textSecondary
            elide: Text.ElideRight
            text: {
                if (root.view.isText)
                    return root.view.chapter ?? root.view.book.by;
                const its = Words.name(root.view.book);
                return its === root.view.book?.by || !root.view.book?.by ? "" : its;
            }
        }

        SeekBar {
            id: bar

            width: parent.width
            metrics: root.metrics
            goesLeft: root.view.goesLeft === true
            enabled: root.view.places !== undefined
            opacity: enabled ? 1 : 0
            value: root.view.place ?? 0
            last: Math.max(1, (root.view.places ?? 1) - 1)
            mark: root.view.backPlace ?? -1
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
                text: root.view.pages === undefined ? "" : qsTr("%Ln pages", "", root.view.pages)
            }
        }

        Item {
            width: parent.width
            height: Math.max(moves.height, changes.height)

            Side {
                id: moves

                pair: changes
                count: root.moving
            }

            Side {
                id: changes

                pair: moves
                anchors.right: parent.right
                start: root.moving
                count: root.buttons.length - root.moving
            }
        }
    }
}

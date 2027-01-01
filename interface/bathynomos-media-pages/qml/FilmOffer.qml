import QtQuick
import BathynomOS.Design
import BathynomOS.Media

// What is offered over a film: to skip its intro, or the episode that follows once the
// credits start.
Item {
    id: root

    required property MediaSpace space
    required property Metrics metrics

    readonly property var view: space.film
    readonly property bool upright: height > width
    readonly property var next: view.next
    readonly property string accept: {
        if (view.offersIntro)
            return qsTr("Skip intro");
        return next !== undefined && view.declines ? watchesCredits : qsTr("Play");
    }
    //: Goes on with this episode rather than with the next one.
    readonly property string watchesCredits: qsTr("Watch the credits")

    PillButton {
        x: root.metrics.marginX
        y: root.metrics.contentBottom - height
        visible: root.view.offersIntro === true
        metrics: root.metrics
        focused: true
        text: qsTr("Skip intro")

        Tap {
            metrics: root.metrics
            alone: true
            onTapped: root.space.answerOffer(true)
        }
    }

    Rectangle {
        x: root.width - root.metrics.marginX - width
        y: root.metrics.contentBottom - height
        width: content.width + 2 * content.x
        height: content.height + 2 * content.y
        visible: root.next !== undefined
        radius: root.metrics.radiusLarge
        color: Tokens.bgElevated

        Row {
            id: content

            x: root.metrics.space4
            y: x
            spacing: x

            CoverArt {
                id: still

                // An upright phone has the width of the buttons alone.
                visible: covered && !root.upright
                height: words.height
                width: height * 16 / 9
                cover: root.next?.cover ?? ""
                leftRadius: root.metrics.radiusSmall
                rightRadius: root.metrics.radiusSmall
            }

            Column {
                id: words

                spacing: root.metrics.space3

                UiText {
                    metrics: root.metrics
                    textStyle: UiText.Label
                    color: Tokens.textSecondary
                    text: root.view.nextIn === undefined ? qsTr("Next episode") :
                    //: %1 is how many seconds are left before it starts.
                    qsTr("Next episode in %1 s").arg(Words.number(root.view.nextIn))
                }

                UiText {
                    width: answers.width
                    metrics: root.metrics
                    textStyle: UiText.Heading
                    elide: Text.ElideRight
                    text: root.next === undefined ? "" : Words.name(root.next)
                }

                Row {
                    id: answers

                    spacing: root.metrics.space3

                    PillButton {
                        metrics: root.metrics
                        minWidth: 0
                        icon: "play"
                        focused: !root.view.declines
                        text: qsTr("Play")

                        Tap {
                            metrics: root.metrics
                            alone: true
                            onTapped: root.space.answerOffer(true)
                        }
                    }

                    PillButton {
                        metrics: root.metrics
                        minWidth: 0
                        focused: root.view.declines === true
                        text: root.watchesCredits

                        Tap {
                            metrics: root.metrics
                            alone: true
                            onTapped: root.space.answerOffer(false)
                        }
                    }
                }
            }
        }
    }
}

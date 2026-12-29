pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// The achievements of a game: a row for each, and what has the focus beside
// them, or its description over the hints on a narrow screen.
Item {
    id: root

    required property Metrics metrics
    // The name of the game.
    required property string game
    // In the order of the rows, a `{ title, description, picture, unlocked, count,
    // target }` for each: `unlocked` is when it was, in milliseconds since 1970, or
    // undefined; `count` of `target` is how far the player is, or undefined.
    required property var achievements
    required property int focusIndex
    // Whether the focused row is drawn focused.
    required property bool showsFocus
    readonly property string title: Strings.achievements
    // Beside the title.
    readonly property string aside: {
        const unlocked = achievements.filter(achievement => achievement.unlocked !== undefined).length;
        return `${game} · ${Strings.outOf(unlocked, achievements.length)}`;
    }
    readonly property var hints: [
        {
            button: HintBar.Back,
            label: qsTr("Back")
        }
    ]
    readonly property var focused: achievements[focusIndex] ?? null

    // The line about how far the player is; empty when nothing is known.
    function progress(achievement): string {
        return achievement?.count === undefined ? "" : Strings.outOf(achievement.count, achievement.target);
    }

    // The list meets an edge.
    function nudge(direction: int) {
        push.play(direction);
    }

    ChoiceList {
        id: list

        x: root.metrics.marginX - root.metrics.rowPadding
        y: root.metrics.contentTop
        width: root.metrics.narrow ? parent.width - 2 * x : Math.round(parent.width * root.metrics.listShare) - x
        maxHeight: (root.metrics.narrow ? explanation.y - root.metrics.space3 : root.metrics.contentBottom) - y
        metrics: root.metrics
        focusIndex: root.focusIndex
        showsFocus: root.showsFocus
        rows: root.achievements.map(achievement => ({
                    picture: achievement.picture,
                    locked: achievement.unlocked === undefined,
                    text: achievement.title,
                    detail: root.metrics.narrow ? "" : achievement.description,
                    value: achievement.unlocked === undefined ? root.progress(achievement) : WallClock.day(achievement.unlocked, WallClock.today)
                }))
        transform: Nudge {
            id: push

            metrics: root.metrics
        }
    }

    ScrollIndicator {
        x: list.x + list.width + root.metrics.scrollIndicatorGap
        y: list.y
        height: list.height
        metrics: root.metrics
        total: list.contentHeight
        shown: list.height
        from: list.contentY
    }

    SettingsPreview {
        x: list.x + list.width + root.metrics.space7
        y: list.y
        width: parent.width - root.metrics.marginX - x
        height: root.metrics.contentBottom - y
        visible: !root.metrics.narrow
        metrics: root.metrics
        name: root.focused?.title ?? ""
        text: {
            if (root.focused === null)
                return "";
            const state = root.focused.unlocked === undefined ? root.progress(root.focused)
            //: %1 is the day the player unlocked an achievement, such as "Today" or "18 July 2026".
            : qsTr("Unlocked: %1").arg(WallClock.day(root.focused.unlocked, WallClock.today));
            return [root.focused.description, state].filter(line => line !== "").join("\n");
        }
        picture: Item {
            implicitHeight: root.metrics.previewIcon

            AchievementPicture {
                width: parent.height
                height: width
                radius: root.metrics.radiusMedium
                metrics: root.metrics
                picture: root.focused?.picture ?? ""
                locked: root.focused?.unlocked === undefined
            }
        }
    }

    UiText {
        id: explanation

        x: root.metrics.marginX
        y: root.metrics.contentBottom - Math.max(height, 2 * root.metrics.labelLine)
        width: parent.width - 2 * x
        visible: root.metrics.narrow
        metrics: root.metrics
        textStyle: UiText.Label
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        text: root.focused?.description ?? ""
    }
}

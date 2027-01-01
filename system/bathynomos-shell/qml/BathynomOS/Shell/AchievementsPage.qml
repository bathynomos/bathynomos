pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// The achievements of a game: a row for each, and what has the focus beside
// them, or its description over the hints on a narrow screen.
Item {
    id: root

    required property ShellController shell
    required property Metrics metrics
    // Whether the page has the focus, and its edges answer.
    required property bool active
    // Converted once for all the rows.
    readonly property var achievements: shell.achievementList
    readonly property int focusIndex: shell.achievementFocus
    // Beside the title.
    readonly property string aside: {
        const unlocked = achievements.filter(achievement => !achievement.locked).length;
        const game = shell.achievementListGame;
        const counts = achievements.length > 0 ? Strings.outOf(unlocked, achievements.length) : "";
        return game < 0 ? "" : [shell.titleName(game), counts].filter(part => part !== "").join(" · ");
    }
    readonly property var hints: [
        {
            button: HintBar.Back,
            label: qsTr("Back")
        }
    ]
    readonly property var focused: achievements[focusIndex] ?? null

    // The day of the unlock, or how far the player is; empty when nothing is known.
    function state(achievement): string {
        if (!achievement.locked)
            return Strings.unlockDay(achievement);
        return achievement.target > 0 ? Strings.outOf(achievement.value, achievement.target) : "";
    }

    ChoiceList {
        id: list

        x: root.metrics.marginX - root.metrics.rowPadding
        y: root.metrics.contentTop
        width: root.metrics.narrow ? parent.width - 2 * x : Math.round(parent.width * root.metrics.listShare) - x
        maxHeight: (root.metrics.narrow ? explanation.y - root.metrics.space3 : root.metrics.contentBottom) - y
        metrics: root.metrics
        focusIndex: root.focusIndex
        showsFocus: root.active
        rows: root.achievements.map(achievement => ({
                    picture: achievement.picture,
                    locked: achievement.locked,
                    text: achievement.title,
                    detail: root.metrics.narrow ? "" : achievement.description,
                    value: root.state(achievement)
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
        from: list.scroll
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
            const state = root.state(root.focused);
            //: %1 is the day the player unlocked an achievement, such as "Today" or "18 July 2026".
            const said = root.focused.locked || state === "" ? state : qsTr("Unlocked: %1").arg(state);
            return [root.focused.description, said].filter(line => line !== "").join("\n");
        }
        picture: Item {
            implicitHeight: root.metrics.previewIcon

            AchievementPicture {
                width: parent.height
                height: width
                radius: root.metrics.radiusMedium
                metrics: root.metrics
                picture: root.focused?.picture ?? ""
                locked: root.focused?.locked ?? true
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

    Connections {
        target: root.shell
        enabled: root.active

        function onBoundaryReached(direction) {
            push.play(direction);
        }
    }
}

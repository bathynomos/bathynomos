import QtQuick
import BathynomOS.Design

// BathynomOS's logo alone, on every output. As the console starts, the woodlouse walks
// in, rolls into a ball along the name and is its O; it blinks while the console waits.
// As it powers off or restarts, the logo goes, the eye last. Nothing waits for it.
Rectangle {
    id: root

    required property Metrics metrics
    // Whether the scene covers what is under it, which it does at once unless
    // it fades.
    property bool showing: true
    property bool fades: false
    // Whether the machine draws too slowly for a fade to show. The console
    // then stops without one, since logind waits for the scene for a few seconds
    // only, and the logo stays still: it would be gone before it shows.
    property bool slow: false
    // Whether the console powers off or restarts.
    property bool leaving: false
    // Whether the logo stays still, as with reduced motion.
    property bool still: Motion.reduced

    property real cover: showing ? 1 : 0
    // Whether the console began to stop on such a machine.
    property bool atOnce: false
    // Since the woodlouse came, or the logo began to go, in seconds.
    property real elapsed: clock.elapsedTime
    readonly property var moment: still || atOnce ? atRest : leaving ? goes(elapsed) : givenUp && !showing ? leftover : comes(elapsed)
    // Whether the console went on after all: what is left of the logo fades with the scene.
    property bool givenUp: false
    // What showed when the console began to stop, or went on.
    property var leftover: alone
    // The pose that follows the last one of the woodlouse is the ball.
    readonly property int asBall: Logo.curlPoses + 1
    readonly property real size: Math.min(metrics.bootLogoSize, (width - 2 * metrics.marginX) * Logo.height / Logo.width(metrics.bootLogoSize))
    // The whole logo without a movement. Across, all is in the units of the drawing.
    // `turn`, in degrees, is what is left of the roll, and `walked` is in seconds.
    readonly property var atRest: ({
            alone: false,
            pose: asBall,
            x: Logo.middle(size),
            turn: 0,
            walked: 0,
            shut: 0,
            lettersEnd: Logo.width(size),
            letters: 1,
            body: 1,
            eye: 1
        })
    // The ball in the middle of the scene, larger.
    readonly property var alone: Object.assign({}, atRest, {
        alone: true
    })

    // How far it goes as it walks, recoils and rolls up.
    readonly property real walkLength: 1.3 * Logo.height
    readonly property real recoil: 0.05 * Logo.height
    readonly property real curlLength: 0.6 * Logo.height

    // When each movement of the start ends, in seconds.
    readonly property real walks: 0.55
    readonly property real recoils: walks + 0.12
    readonly property real rollsUp: recoils + 0.3
    readonly property real rolls: rollsUp + 0.95
    readonly property real looks: rolls + 0.18
    // When the last of the logo is gone.
    readonly property real gone: 0.65

    // The part of the way from `from` to `to` where `time` is, from 0 to 1.
    function part(time: real, from: real, to: real): real {
        return Math.min(1, Math.max(0, (time - from) / (to - from)));
    }

    function smooth(x: real): real {
        return x * x * (3 - 2 * x);
    }

    // How far the ball rolls as it turns by `degrees`.
    function rolled(degrees: real): real {
        return degrees * Math.PI / 180 * Logo.ballRadius;
    }

    function comes(time: real): var {
        if (time >= looks)
            return atRest;
        // What the ball turns by from the last pose to its place in the name.
        const wholeTurn = 645;
        const rollStart = atRest.x - rolled(wholeTurn);
        const curlStart = rollStart - curlLength;
        const stance = Object.assign({}, atRest, {
            pose: 0,
            walked: Math.min(time, walks),
            lettersEnd: 0
        });
        if (time < walks) {
            const lit = part(time, 0, 0.15);
            const ahead = walkLength * Math.pow(1 - time / walks, 1.5);
            return Object.assign(stance, {
                x: curlStart - ahead,
                body: lit,
                eye: lit
            });
        }
        if (time < recoils) {
            const back = part(time, walks, recoils);
            return Object.assign(stance, {
                x: curlStart - recoil * Math.sin(Math.PI * back),
                turn: -3.5 * Math.sin(Math.PI * back),
                shut: smooth(back)
            });
        }
        stance.shut = 1;
        if (time < rollsUp) {
            const curled = part(time, recoils, rollsUp);
            // The poses turn it so that it leaves the last one at the speed of the roll.
            const speed = rolled(wholeTurn) * (rollsUp - recoils) / (rolls - rollsUp);
            return Object.assign(stance, {
                pose: Math.min(asBall - 1, Math.max(1, Math.round(curled * asBall))),
                x: curlStart + curlLength * smooth(curled) + speed * curled * curled * (curled - 1)
            });
        }
        // It slows down until it is in its place, on the letters that it uncovers.
        const way = part(time, rollsUp, rolls);
        const left = wholeTurn * (1 - smooth(way) - way * (1 - way) * (1 - way));
        const looked = part(time, rolls, looks);
        const x = atRest.x - rolled(left);
        return Object.assign(stance, {
            pose: asBall,
            x: x,
            turn: -left,
            shut: 1 - smooth(looked),
            lettersEnd: x + (atRest.lettersEnd - x) * looked
        });
    }

    // The screen goes dark about 0.8 s after the console begins to stop, sooner on some
    // machines: the eye is out before, and a cut shows only what is left of the logo.
    function goes(time: real): var {
        return Object.assign({}, leftover, {
            letters: 1 - smooth(part(time, 0, 0.28)),
            body: leftover.body * (1 - smooth(part(time, 0.12, 0.42))),
            eye: leftover.eye * (1 - smooth(part(time, 0.42, gone))),
            shut: Math.max(leftover.shut, smooth(part(time, 0.34, gone)))
        });
    }

    // Dark whatever the theme: it joins the black of a screen that starts or stops.
    color: Tokens.darkPalette.bgBase
    opacity: atOnce ? 1 : cover
    visible: opacity > 0
    onLeavingChanged: {
        if (leaving)
            leftover = elapsed > 0 ? comes(elapsed) : alone;
        else
            leftover = still || atOnce ? atRest : goes(elapsed);
        atOnce = leaving && slow;
        givenUp = !leaving;
        clock.reset();
    }
    // The next time that the scene shows, it starts anew.
    onVisibleChanged: if (!visible) {
        givenUp = false;
        clock.reset();
    }

    CrossFade on cover {
        enabled: root.fades
    }

    Wordmark {
        id: name

        anchors.centerIn: parent
        visible: !root.moment.alone
        metrics: root.metrics
        size: root.size
        color: Tokens.darkPalette.textPrimary
        surface: root.color
        lettersEnd: root.moment.lettersEnd
        lettersOpacity: root.moment.letters
        ballX: root.moment.x
        ball.visible: root.moment.pose === root.asBall
        ball.rotation: root.moment.turn
        ball.shut: Math.max(root.moment.shut, blink.shut)
        ball.bodyOpacity: root.moment.body
        ball.eyeOpacity: root.moment.eye

        Woodlouse {
            x: root.moment.x * name.factor
            y: name.ball.y + name.ball.height
            visible: root.moment.pose < root.asBall
            rotation: root.moment.turn
            size: root.size
            color: name.color
            pose: Math.min(root.moment.pose, root.asBall - 1)
            walked: root.moment.walked
            shut: root.moment.shut
            bodyOpacity: root.moment.body
            eyeOpacity: root.moment.eye
        }
    }

    LogoBall {
        anchors.centerIn: parent
        visible: root.moment.alone
        diameter: root.metrics.bootBallSize
        color: name.color
        shut: root.moment.shut
        bodyOpacity: root.moment.body
        eyeOpacity: root.moment.eye
    }

    FrameAnimation {
        id: clock

        running: root.visible && !root.still && !root.atOnce && elapsedTime < (root.leaving ? root.gone : root.looks)
    }

    // Between two blinks, nothing is drawn.
    Timer {
        interval: Tokens.blinkInterval
        repeat: true
        running: root.visible && !root.leaving && root.moment === root.atRest && !root.still
        onTriggered: blink.start()
        onRunningChanged: if (!running)
            blink.complete()
    }

    SequentialAnimation {
        id: blink

        property real shut: 0

        NumberAnimation {
            target: blink
            property: "shut"
            to: 1
            duration: Tokens.durationFast
            easing.type: Tokens.easingMove
        }
        NumberAnimation {
            target: blink
            property: "shut"
            to: 0
            duration: Tokens.durationFast
            easing.type: Tokens.easingMove
        }
    }
}

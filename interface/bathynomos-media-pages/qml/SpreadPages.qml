pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Media

// One page or two side by side, and those before and after beside them, for the
// finger that pulls them.
Item {
    id: root

    required property MediaSpace space
    required property Metrics metrics

    // That of a text.
    property string ink

    readonly property var view: space.book
    // Where the next pages are: on the right, or on the left.
    readonly property int side: view.goesLeft ? -1 : 1
    // Turning a page pulled this far goes on by itself, as a share of the screen,
    // or let go this fast, in pixels a second.
    readonly property real enough: 0.12
    readonly property real fast: 400

    // Nothing is over the pages: a finger there is meant for them.
    readonly property bool free: !view.controls && !view.contents && !view.ended

    property int spread: -1
    // The page that the reader is on, and how the book was cut then.
    property int page: -1
    property int spreads: 0
    // The spread that is seen, or how far it is on the way to another.
    property real position: 0
    property real zoom: 1
    property real cornerX: 0
    property real cornerY: 0
    // The fingers hold the pages, or threw them: these are where they tell.
    readonly property bool touched: drag.active || pinch.active || space.flying
    // Where the zoom and the corner are going.
    property real aimZoom: 1
    property real aimX: 0
    property real aimY: 0
    // The zoom that the pictures are made for.
    property real settledZoom: 1

    function follow() {
        const isTurned = view.spread !== spread;
        if (isTurned) {
            // Pages that are only put side by side otherwise do not move.
            const slides = view.spreads === spreads && Math.abs(view.spread - spread) === 1 && view.page !== page;
            spread = view.spread;
            slide.stop();
            if (slides && !Motion.reduced) {
                position = near(position);
                settle(0);
            } else {
                position = spread;
            }
        }
        page = view.page ?? -1;
        spreads = view.spreads;
        // The view is also told anew for what changes nothing here.
        if (!isTurned && aimZoom === view.zoom && aimX === view.x && aimY === view.y)
            return;
        aimZoom = view.zoom;
        aimX = view.x;
        aimY = view.y;
        if (isTurned || touched || Motion.reduced) {
            glide.stop();
            zoom = aimZoom;
            cornerX = aimX;
            cornerY = aimY;
        } else {
            glide.restart();
        }
        if (settledZoom !== aimZoom)
            refine.restart();
    }

    // Only the spreads beside the one that is read are there.
    function near(position: real): real {
        return Math.min(Math.max(spread - 1, position), spread + 1);
    }

    // Goes on to the spread, at this speed at first, in pages a second.
    function settle(speed: real) {
        const way = Math.abs(spread - position);
        // The curve starts three times as fast as it is on average.
        const lasts = speed > 0 ? 3000 * way / speed : Tokens.durationSlow;
        slide.stop();
        slide.duration = Math.min(Math.max(Tokens.durationFast, lasts), Tokens.durationSlow);
        slide.to = spread;
        slide.start();
    }

    clip: true
    onViewChanged: {
        if (view.display !== undefined)
            follow();
    }
    Component.onCompleted: {
        settledZoom = view.zoom;
        follow();
    }

    NumberAnimation {
        id: slide

        target: root
        property: "position"
        easing.type: Easing.OutCubic
    }

    ParallelAnimation {
        id: glide

        Glide {
            property: "zoom"
            to: root.aimZoom
        }

        Glide {
            property: "cornerX"
            to: root.aimX
        }

        Glide {
            property: "cornerY"
            to: root.aimY
        }
    }

    component Glide: NumberAnimation {
        target: root
        duration: Tokens.durationBase
        easing.type: Tokens.easingEnter
    }

    Timer {
        id: refine

        interval: Tokens.durationSlow
        onTriggered: root.settledZoom = root.aimZoom
    }

    Repeater {
        model: 3

        delegate: Item {
            id: slot

            required property int index

            // Each place keeps its spread as long as it is beside the one that is seen.
            readonly property int spread: root.spread - 1 + (index - root.spread % 3 + 4) % 3
            readonly property bool seen: spread === root.spread
            readonly property var about: {
                root.view;
                return spread >= 0 && spread < root.view.spreads ? root.space.spreadAt(spread) : ({});
            }
            readonly property var pages: about.pages ?? []
            // One that is left goes away as it was, and the next comes from its start.
            property bool isLeft: false
            property real leftX
            property real leftY
            readonly property real cornerX: seen ? root.cornerX : isLeft ? leftX : about.x ?? 0
            readonly property real cornerY: seen ? root.cornerY : isLeft ? leftY : about.y ?? 0

            onSeenChanged: {
                isLeft = !seen;
                leftX = root.cornerX;
                leftY = root.cornerY;
            }
            onVisibleChanged: {
                if (!visible)
                    isLeft = false;
            }

            x: Math.round((spread - root.position) * root.side * width)
            width: root.width
            height: root.height
            visible: Math.abs(spread - root.position) < 1
            // An enlarged one is larger than its place.
            clip: root.zoom > 1 || root.view.large === true

            Repeater {
                model: 2

                delegate: PagePicture {
                    required property int index

                    readonly property var page: slot.pages[index] ?? null
                    readonly property real farX: page ? (page.x + page.width) * root.zoom - slot.cornerX : 0
                    readonly property real farY: page ? (page.y + page.height) * root.zoom - slot.cornerY : 0

                    visible: page !== null
                    // Two pages side by side share an edge.
                    x: page ? Math.round(page.x * root.zoom - slot.cornerX) : 0
                    y: page ? Math.round(page.y * root.zoom - slot.cornerY) : 0
                    width: Math.round(farX) - x
                    height: Math.round(farY) - y
                    metrics: root.metrics
                    picture: page?.picture ?? ""
                    details: root.ink === "" ? "" : `/${root.ink}`
                    place: root.ink === "" ? "" : `${slot.spread}`
                    wide: page ? Math.round(page.width * (slot.seen ? root.settledZoom : 1) * Screen.devicePixelRatio) : 0
                }
            }
        }
    }

    TapHandler {
        property bool stops: false

        acceptedDevices: PointerDevice.TouchScreen | PointerDevice.Stylus
        onPressedChanged: {
            if (pressed)
                stops = root.space.catchPage();
        }
        onTapped: point => {
            // It was meant for a page that was still moving.
            if (stops)
                return;
            const x = point.position.x / root.width;
            if (root.view.controls || root.view.settings || x > 0.3 && x < 0.7)
                root.space.toggleControls();
            else
                root.space.goAside(x > 0.5);
        }
    }

    // An enlarged page goes on once the finger lets it go, as a list does.
    FrameAnimation {
        running: root.space.flying
        onTriggered: root.space.fly()
    }

    DragHandler {
        id: drag

        // The finger has moved far enough, and the pages have not followed it yet.
        property bool isFresh
        // The finger pulls the spread, and does not move over a large page.
        property bool turns
        // Where the finger was when it touched the screen, when the pages started to follow
        // it, and last; and where they were.
        property vector2d touched
        property vector2d start
        property vector2d last
        property real position
        property vector2d velocity

        function take(now: vector2d) {
            touched = last;
            const way = now.minus(touched);
            const goesOn = way.x > 0 ? root.view.goesOnLeft : root.view.goesOnRight;
            turns = !root.view.large || !goesOn && Math.abs(way.x) > Math.abs(way.y);
            start = now;
            if (turns) {
                slide.stop();
                position = root.position;
            }
        }

        function letGo() {
            if (!turns) {
                root.space.throwPage(velocity.x, velocity.y);
                return;
            }
            const pulled = last.minus(touched);
            // In pages.
            const way = -pulled.x * root.side / root.width;
            const speed = -velocity.x * root.side / root.width;
            const isFast = Math.abs(velocity.x) > root.fast;
            // One that goes back quickly has changed its mind.
            const isMeant = isFast ? speed * way > 0 : Math.abs(way) > root.enough;
            if (isMeant && Math.abs(pulled.x) > Math.abs(pulled.y))
                root.space.turnPage(way > 0);
            root.settle(isFast ? Math.abs(speed) : 0);
        }

        target: null
        acceptedDevices: PointerDevice.TouchScreen | PointerDevice.Stylus
        enabled: root.free
        onActiveChanged: isFresh = active
        onGrabChanged: (transition, point) => {
            if (transition === PointerDevice.UngrabExclusive) {
                // One that stayed in its place, as Android counts it.
                if (point.timestamp - point.lastTimestamp > 40)
                    velocity = Qt.vector2d(0, 0);
                letGo();
            } else if (transition === PointerDevice.CancelGrabExclusive) {
                root.settle(0);
            }
        }
        onPersistentTranslationChanged: {
            if (!active)
                return;
            const now = persistentTranslation;
            if (isFresh) {
                take(now);
                isFresh = false;
            } else if (turns) {
                const to = position - (now.x - start.x) * root.side / root.width;
                // Harder where there is no page.
                root.position = root.near(to < 0 ? to / 4 : to);
            } else {
                root.space.drag(last.x - now.x, last.y - now.y);
            }
            last = now;
            velocity = centroid.velocity;
        }
    }

    PinchHandler {
        id: pinch

        // Between the fingers.
        property point middle

        target: null
        acceptedDevices: PointerDevice.TouchScreen
        enabled: root.free
        onActiveChanged: middle = centroid.position
        onScaleChanged: delta => root.space.zoomAt(root.view.zoom * delta, middle.x, middle.y)
        onTranslationChanged: {
            const now = centroid.position;
            root.space.drag(middle.x - now.x, middle.y - now.y);
            middle = now;
        }
    }
}

#include "bathynomos-shell/home_window.h"

#include <QtGui/QGuiApplication>
#include <QtGui/QStyleHints>
#include <QtQuick/QQuickItem>
#include <QtWaylandClient/private/qwayland-wayland.h>
#include <QtWaylandClient/private/qwaylandwindow_p.h>

#include <utility>

namespace bathynomos {

namespace {

constexpr auto queuedOnce =
    static_cast<Qt::ConnectionType>(Qt::QueuedConnection | Qt::SingleShotConnection);
constexpr auto directOnce =
    static_cast<Qt::ConnectionType>(Qt::DirectConnection | Qt::SingleShotConnection);

// In milliseconds. Half of the fade to the boot scene, which has one picture at
// most with longer frames. It is also more than the 100 ms that Qt waits for the
// compositor in a swap, which a window hidden by a game waits in full.
constexpr qint64 slowFrame = 120;

} // namespace

// The frame callback of the boot scene's first frame that covers the window.
class HomeWindow::SceneFrame : public QtWayland::wl_callback
{
public:
    SceneFrame(HomeWindow &window, ::wl_callback *object)
        : QtWayland::wl_callback(object)
        , m_window(window)
    {
    }

    ~SceneFrame() override { wl_callback_destroy(object()); }

    SceneFrame(const SceneFrame &) = delete;
    SceneFrame &operator=(const SceneFrame &) = delete;

protected:
    void callback_done(std::uint32_t) override { Q_EMIT m_window.covered(); }

private:
    HomeWindow &m_window;
};

HomeWindow::HomeWindow(QQmlEngine &engine)
    : QQuickView(&engine, nullptr)
{
    setFlag(Qt::FramelessWindowHint);
}

HomeWindow::~HomeWindow() = default;

void HomeWindow::follow()
{
    // Queued: the content can become ready while the controller publishes a
    // change, and what follows feeds the controller and shows windows.
    connect(rootObject(), SIGNAL(readyChanged()), this, SLOT(contentReady()), queuedOnce);
    // At once: the very next frame counts. Behind a game no other follows,
    // since the compositor asks for none of a window it does not show.
    connect(rootObject(), SIGNAL(revealedChanged()), this, SLOT(revealedChanged()));
    connect(rootObject(), SIGNAL(coveredChanged()), this, SLOT(coveredChanged()));
    connect(rootObject(), SIGNAL(touchSlopChanged()), this, SLOT(touchSlopChanged()));
    touchSlopChanged();
    followFrameTime();
}

void HomeWindow::open()
{
    rootObject()->setProperty("open", true);
}

bool HomeWindow::isPrepared() const
{
    return rootObject()->property("prepared").toBool();
}

void HomeWindow::contentReady()
{
    // Under a boot scene on screen, the content is rendered once before the
    // scene leaves: its first rendering would hold the fade up.
    if (rootObject()->property("shown").toBool()) {
        afterNextFrame([this] { setPrepared(); });
    } else {
        setPrepared();
    }
}

void HomeWindow::setPrepared()
{
    rootObject()->setProperty("prepared", true);
    Q_EMIT prepared();
}

void HomeWindow::revealedChanged()
{
    if (rootObject()->property("revealed").toBool()) {
        afterNextFrame([this] { Q_EMIT revealed(); });
    }
}

void HomeWindow::coveredChanged()
{
    if (rootObject()->property("covered").toBool()) {
        connect(this, &QQuickWindow::afterSynchronizing, this, &HomeWindow::followSceneFrame,
                directOnce);
        update();
    }
}

void HomeWindow::followSceneFrame()
{
    // A swap only hands the frame over. On a slow machine the compositor still
    // draws the one before it, and a power off let go on then would take the
    // display first. This runs on the render thread, before it commits the frame,
    // while the main thread waits: that one dispatches the answer.
    auto *window = dynamic_cast<QtWaylandClient::QWaylandWindow *>(handle());
    if (window && window->wlSurface()) {
        m_sceneFrame = std::make_unique<SceneFrame>(*this, wl_surface_frame(window->wlSurface()));
    }
}

void HomeWindow::touchSlopChanged()
{
    // Qt has one distance for every window; that of the primary output holds.
    if (const int slop = rootObject()->property("touchSlop").toInt(); slop > 0) {
        QGuiApplication::styleHints()->setStartDragDistance(slop);
    }
}

void HomeWindow::followFrameTime()
{
    connect(
        this, &QQuickWindow::beforeSynchronizing, this, [this] { m_frame.start(); },
        Qt::DirectConnection);
    // Without a graphics card, the swap is what draws.
    connect(
        this, &QQuickWindow::frameSwapped, this,
        [this] {
            const bool slow = m_frame.hasExpired(slowFrame);
            if (slow == m_slow) {
                return;
            }
            m_slow = slow;
            QMetaObject::invokeMethod(
                this, [this, slow] { rootObject()->setProperty("slow", slow); },
                Qt::QueuedConnection);
        },
        Qt::DirectConnection);
}

void HomeWindow::afterNextFrame(std::function<void()> then)
{
    // A frame synchronized before now may be swapped at any time: only one
    // synchronized from now on counts. That is told on the render thread.
    connect(this, &QQuickWindow::afterSynchronizing, this,
            [this, then = std::move(then)] {
                connect(this, &QQuickWindow::frameSwapped, this, then, queuedOnce);
            },
            directOnce);
    update();
}

} // namespace bathynomos

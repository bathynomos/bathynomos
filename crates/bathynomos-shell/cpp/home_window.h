#pragma once

#include <QtCore/QElapsedTimer>
#include <QtQuick/QQuickView>

#include <functional>
#include <memory>

namespace bathynomos {

// The window of an output, a ShellWindow in QML: home or a companion, under
// the boot scene.
class HomeWindow : public QQuickView
{
    Q_OBJECT

public:
    explicit HomeWindow(QQmlEngine &engine);
    ~HomeWindow() override;

    // Follows the ShellWindow, once it is loaded.
    void follow();
    // The library is open: loads the content.
    void open();
    // Whether the content can show without a wait.
    bool isPrepared() const;

Q_SIGNALS:
    void prepared();
    // A frame that shows the content is on its way to the screen.
    void revealed();
    // The compositor has drawn the boot scene of a console that restarts or
    // powers off.
    void covered();

private Q_SLOTS:
    void contentReady();
    void revealedChanged();
    void coveredChanged();
    void touchSlopChanged();

private:
    class SceneFrame;

    // Runs `then` once a frame with the present state of the scene has been
    // swapped.
    void afterNextFrame(std::function<void()> then);
    void setPrepared();
    // Tells the ShellWindow when the frames become too slow for a fade, or
    // fast enough again.
    void followFrameTime();

    // Asks the compositor to tell when it draws the frame being rendered.
    void followSceneFrame();

    std::unique_ptr<SceneFrame> m_sceneFrame;
    // For the thread that renders alone.
    QElapsedTimer m_frame;
    bool m_slow = false;
};

} // namespace bathynomos

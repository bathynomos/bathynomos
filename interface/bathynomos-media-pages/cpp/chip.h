#pragma once

#include <QtCore/QSize>
#include <QtCore/QString>
#include <QtQuick/QSGTexture>

#include <memory>

class QQuickWindow;

namespace bathynomos::media {

struct Shown;

// The render node of the chip that draws this window, if its driver draws from the memory of
// another process. Called on the thread that draws, here and below.
QString chipOf(const QQuickWindow &window);

// A texture that is the memory where another process has drawn.
class ChipTexture
{
public:
    // None if the driver refuses it.
    static std::unique_ptr<ChipTexture> of(const Shown &picture, QQuickWindow &window);
    ~ChipTexture();
    Q_DISABLE_COPY_MOVE(ChipTexture)

    QSGTexture *texture() const { return m_texture.get(); }

private:
    explicit ChipTexture(unsigned int name) : m_name(name) {}

    unsigned int m_name;
    std::unique_ptr<QSGTexture> m_texture;
};

} // namespace bathynomos::media

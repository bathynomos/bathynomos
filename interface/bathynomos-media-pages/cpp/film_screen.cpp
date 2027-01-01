#include "bathynomos-media-pages/film_screen.h"

#include "bathynomos-media-pages/src/screen.cxx.h"

#include <QtQuick/QQuickWindow>
#include <QtQuick/QSGSimpleTextureNode>

#include <utility>

namespace bathynomos::media {

namespace {

// Gives back a picture that Qt needs no more, from any thread.
void giveBack(void *picture)
{
    ::rust::Box<Shown>::from_raw(static_cast<Shown *>(picture));
}

} // namespace

void FilmScreen::show(::rust::Box<Shown> picture)
{
    const auto *pixels = picture->pixels();
    const auto width = static_cast<int>(picture->width());
    const auto height = static_cast<int>(picture->height());
    const auto stride = static_cast<qsizetype>(picture->stride());
    m_picture = QImage(pixels, width, height, stride, QImage::Format_RGBX8888, giveBack,
                       picture.into_raw());
    Q_EMIT changed();
}

void FilmScreen::clear()
{
    m_picture = QImage();
    Q_EMIT changed();
}

QVariant FilmScreen::object()
{
    return QVariant::fromValue(static_cast<QObject *>(this));
}

std::unique_ptr<FilmScreen> newFilmScreen()
{
    return std::make_unique<FilmScreen>();
}

FilmPicture::FilmPicture(QQuickItem *parent)
    : QQuickItem(parent)
{
    setFlag(ItemHasContents);
}

void FilmPicture::setScreen(QObject *screen)
{
    auto *shown = qobject_cast<FilmScreen *>(screen);
    if (shown == m_screen) {
        return;
    }
    if (m_screen != nullptr) {
        disconnect(m_screen, nullptr, this, nullptr);
    }
    m_screen = shown;
    if (shown != nullptr) {
        connect(shown, &FilmScreen::changed, this, &QQuickItem::update);
    }
    update();
    Q_EMIT screenChanged();
}

// Called on the thread that draws, while that of the views waits.
QSGNode *FilmPicture::updatePaintNode(QSGNode *before, UpdatePaintNodeData * /*data*/)
{
    if (m_screen == nullptr || m_screen->picture().isNull() || width() <= 0 || height() <= 0) {
        delete before;
        m_drawn = 0;
        return nullptr;
    }
    const QImage &picture = m_screen->picture();
    auto *node = static_cast<QSGSimpleTextureNode *>(before);
    if (node == nullptr) {
        node = new QSGSimpleTextureNode;
        node->setOwnsTexture(true);
        node->setFiltering(QSGTexture::Linear);
        m_drawn = 0;
    }
    if (m_drawn != picture.cacheKey()) {
        m_drawn = picture.cacheKey();
        node->setTexture(window()->createTextureFromImage(picture, QQuickWindow::TextureIsOpaque));
    }
    node->setRect(boundingRect());
    return node;
}

} // namespace bathynomos::media

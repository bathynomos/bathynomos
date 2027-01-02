#include "bathynomos-media-pages/film_screen.h"

#include "bathynomos-media-pages/chip.h"
#include "bathynomos-media-pages/src/screen.cxx.h"

#include <QtCore/QRunnable>
#include <QtGui/QImage>
#include <QtQuick/QQuickWindow>
#include <QtQuick/QSGSimpleTextureNode>

#include <utility>

namespace bathynomos::media {

namespace {

using Picture = std::shared_ptr<::rust::Box<Shown>>;

// Gives back a picture that Qt needs no more, from any thread.
void giveBack(void *picture)
{
    delete static_cast<Picture *>(picture);
}

QImage imageOf(const Picture &picture)
{
    const Shown &shown = **picture;
    return QImage(shown.pixels(), static_cast<int>(shown.width()),
                  static_cast<int>(shown.height()), static_cast<qsizetype>(shown.stride()),
                  QImage::Format_RGBX8888, giveBack, new Picture(picture));
}

// What the chip draws from, and the picture, which the program must not change meanwhile.
struct OnChip
{
    Picture picture;
    std::unique_ptr<ChipTexture> texture;
};

class FilmNode : public QSGSimpleTextureNode
{
public:
    FilmNode() { setFiltering(QSGTexture::Linear); }

    const Shown *picture() const { return m_picture; }

    // Tells whether the driver takes it.
    bool show(const Picture &picture, QQuickWindow &window)
    {
        OnChip now{ picture, nullptr };
        std::unique_ptr<QSGTexture> copied;
        if ((*picture)->is_on_chip()) {
            now.texture = ChipTexture::of(**picture, window);
            if (now.texture == nullptr) {
                return false;
            }
            setTexture(now.texture->texture());
        } else {
            copied.reset(
                window.createTextureFromImage(imageOf(picture), QQuickWindow::TextureIsOpaque));
            setTexture(copied.get());
            now.picture = nullptr;
        }
        m_picture = &**picture;
        m_copied = std::move(copied);
        // The chip may still draw the window with the one before.
        m_before = std::exchange(m_now, std::move(now));
        return true;
    }

private:
    // Only to tell it from another.
    const Shown *m_picture = nullptr;
    std::unique_ptr<QSGTexture> m_copied;
    OnChip m_now;
    OnChip m_before;
};

} // namespace

FilmScreen::FilmScreen(::rust::Box<Listener> listener)
    : m_listener(std::move(listener))
{
}

FilmScreen::~FilmScreen() = default;

void FilmScreen::show(::rust::Box<Shown> picture)
{
    m_picture = std::make_shared<::rust::Box<Shown>>(std::move(picture));
    Q_EMIT changed();
}

void FilmScreen::clear()
{
    m_picture.reset();
    Q_EMIT changed();
}

QVariant FilmScreen::object()
{
    return QVariant::fromValue(static_cast<QObject *>(this));
}

std::unique_ptr<FilmScreen> newFilmScreen(::rust::Box<Listener> listener)
{
    return std::make_unique<FilmScreen>(std::move(listener));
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
    lookForChip();
    update();
    Q_EMIT screenChanged();
}

void FilmPicture::itemChange(ItemChange change, const ItemChangeData &data)
{
    if (change == ItemSceneChange) {
        lookForChip();
    }
    QQuickItem::itemChange(change, data);
}

void FilmPicture::lookForChip()
{
    if (window() == nullptr || m_screen == nullptr) {
        return;
    }
    // The views wait while it runs, so that the screen is there if the item still has it.
    const auto look = [item = QPointer(this)] {
        if (item != nullptr && item->m_screen != nullptr && item->window() != nullptr) {
            const std::string chip = chipOf(*item->window()).toStdString();
            item->m_screen->listener().draws_on(chip);
        }
    };
    window()->scheduleRenderJob(QRunnable::create(look), QQuickWindow::AfterSynchronizingStage);
}

// Called on the thread that draws, while that of the views waits.
QSGNode *FilmPicture::updatePaintNode(QSGNode *before, UpdatePaintNodeData * /*data*/)
{
    auto *node = static_cast<FilmNode *>(before);
    if (m_screen == nullptr || m_screen->picture() == nullptr || width() <= 0 || height() <= 0) {
        delete node;
        return nullptr;
    }
    const auto &picture = m_screen->picture();
    if (node == nullptr) {
        node = new FilmNode;
    }
    if (node->picture() != &**picture && !node->show(picture, *window())) {
        m_screen->listener().draws_on({});
    }
    if (node->texture() == nullptr) {
        delete node;
        return nullptr;
    }
    node->setRect(boundingRect());
    return node;
}

} // namespace bathynomos::media

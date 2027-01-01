#include "bathynomos-media-pages/pictures.h"

#include "bathynomos-media-pages/src/pictures.cxx.h"

#include <QtCore/QBuffer>
#include <QtCore/QFutureWatcher>
#include <QtGui/QImageReader>
#include <QtQuick/QQuickAsyncImageProvider>

#include <cstddef>
#include <memory>
#include <utility>

namespace bathynomos::media {

namespace {

class PictureResponse : public QQuickImageResponse
{
public:
    explicit PictureResponse(QFuture<QImage> picture)
    {
        connect(&m_picture, &QFutureWatcher<QImage>::finished, this,
                &QQuickImageResponse::finished);
        m_picture.setFuture(std::move(picture));
    }

    QQuickTextureFactory *textureFactory() const override
    {
        const QFuture<QImage> picture = m_picture.future();
        return picture.resultCount() > 0
            ? QQuickTextureFactory::textureFactoryForImage(picture.result())
            : nullptr;
    }

    QString errorString() const override
    {
        const QFuture<QImage> picture = m_picture.future();
        return picture.resultCount() > 0 ? QString() : QStringLiteral("no picture");
    }

    void cancel() override { m_picture.cancel(); }

private:
    QFutureWatcher<QImage> m_picture;
};

class PictureProvider : public QQuickAsyncImageProvider
{
public:
    PictureProvider(qsizetype memory, ::rust::Box<Covers> covers)
        : m_shown(std::make_shared<Shown>(memory))
        , m_covers(std::move(covers))
    {
    }

    QQuickImageResponse *requestImageResponse(const QString &id, const QSize &size) override
    {
        const QString address = QStringLiteral("%1 %2x%3").arg(id).arg(size.width()).arg(size.height());
        if (const QImage picture = m_shown->find(address); !picture.isNull()) {
            return new PictureResponse(QtFuture::makeReadyValueFuture(picture));
        }
        auto reply = std::make_unique<Reply>(address, size, m_shown);
        auto *response = new PictureResponse(reply->picture());
        m_covers->read(id.toStdString(), std::move(reply));
        return response;
    }

private:
    std::shared_ptr<Shown> m_shown;
    ::rust::Box<Covers> m_covers;
};

} // namespace

QImage Shown::find(const QString &address)
{
    const QMutexLocker lock(&m_mutex);
    const QImage *picture = m_pictures.object(address);
    return picture == nullptr ? QImage() : *picture;
}

void Shown::keep(const QString &address, const QImage &picture)
{
    const QMutexLocker lock(&m_mutex);
    m_pictures.insert(address, new QImage(picture), picture.sizeInBytes());
}

Reply::Reply(QString address, const QSize &size, std::shared_ptr<Shown> shown)
    : m_address(std::move(address))
    , m_size(size)
    , m_shown(std::move(shown))
{
    m_picture.start();
}

Reply::~Reply()
{
    m_picture.finish();
}

void Reply::finish(::rust::Slice<const std::uint8_t> file)
{
    QByteArray content = QByteArray::fromRawData(reinterpret_cast<const char *>(file.data()),
                                                 static_cast<qsizetype>(file.size()));
    QBuffer buffer(&content);
    QImageReader reader(&buffer);
    const QSize size = reader.size();
    const QSize wanted = size.scaled(m_size, Qt::KeepAspectRatioByExpanding);
    // A JPEG is read smaller at once.
    if (!m_size.isNull() && m_size.isValid() && size.isValid() && wanted.height() < size.height()) {
        reader.setScaledSize(wanted.expandedTo(QSize(1, 1)));
    }
    QImage picture = reader.read();
    if (picture.isNull()) {
        return;
    }
    m_shown->keep(m_address, picture);
    m_picture.addResult(std::move(picture));
}

void provideCovers(QQmlEngine &engine, const QString &name, std::size_t memory,
                   ::rust::Box<Covers> covers)
{
    engine.addImageProvider(name, new PictureProvider(static_cast<qsizetype>(memory), std::move(covers)));
}

} // namespace bathynomos::media

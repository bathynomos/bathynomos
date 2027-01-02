#include "bathynomos-media-pages/pictures.h"

#include "bathynomos-media-pages/src/pictures.cxx.h"

#include <QtCore/QBuffer>
#include <QtCore/QCryptographicHash>
#include <QtCore/QFutureWatcher>
#include <QtCore/QRect>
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
    PictureProvider(qsizetype memory, ::rust::Box<Pictures> pictures)
        : m_shown(std::make_shared<Shown>(memory))
        , m_pictures(std::move(pictures))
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
        m_pictures->read(id.toStdString(), std::move(reply));
        return response;
    }

private:
    std::shared_ptr<Shown> m_shown;
    ::rust::Box<Pictures> m_pictures;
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

/// Nothing else is read: a file chooses no other reader of the system by what it holds.
static QByteArray formatOf(const QByteArray &content)
{
    if (content.startsWith("\xff\xd8\xff")) {
        return "jpeg";
    }
    if (content.startsWith("\x89PNG\r\n\x1a\n")) {
        return "png";
    }
    return content.startsWith("GIF8") ? "gif" : "";
}

/// The size of the picture of a file, which is not read.
static QSize sizeOf(QByteArray content)
{
    QBuffer buffer(&content);
    QImageReader reader(&buffer, formatOf(content));
    reader.setAutoDetectImageFormat(false);
    return reader.size();
}

/// The picture of a file, smaller if it is larger than `wanted`.
static QImage readPicture(QByteArray content, const QSize &wanted)
{
    const QByteArray format = formatOf(content);
    if (format.isEmpty()) {
        return {};
    }
    QBuffer buffer(&content);
    QImageReader reader(&buffer, format);
    reader.setAutoDetectImageFormat(false);
    const QSize size = reader.size();
    const QSize scaled = size.scaled(wanted, Qt::KeepAspectRatioByExpanding);
    // A JPEG is read smaller at once.
    if (!wanted.isNull() && wanted.isValid() && size.isValid() && scaled.height() < size.height()) {
        reader.setScaledSize(scaled.expandedTo(QSize(1, 1)));
    }
    return reader.read();
}

static QByteArray contentOf(::rust::Slice<const std::uint8_t> file)
{
    return QByteArray::fromRawData(reinterpret_cast<const char *>(file.data()),
                                   static_cast<qsizetype>(file.size()));
}

void Reply::finishFile(::rust::Slice<const std::uint8_t> file)
{
    finish(readPicture(contentOf(file), m_size));
}

void Reply::finishPart(::rust::Slice<const std::uint8_t> sheet, std::uint32_t x, std::uint32_t y,
                       std::uint32_t width, std::uint32_t height)
{
    const QByteArray content = contentOf(sheet);
    const QSize size = sizeOf(content);
    if (size.isEmpty()) {
        return;
    }
    // One that is too large to be kept would be read again for each of its parts.
    int shrink = 1;
    while (qint64 { 4 } * (size.width() / shrink) * (size.height() / shrink) > m_shown->most()) {
        shrink *= 2;
    }
    const QByteArray mark = QCryptographicHash::hash(content, QCryptographicHash::Sha1);
    const QString address = QString::fromLatin1(mark.toHex());
    QImage whole = m_shown->find(address);
    if (whole.isNull()) {
        whole = readPicture(content, size / shrink);
        if (whole.isNull()) {
            return;
        }
        m_shown->keep(address, whole);
    }
    const auto side = [shrink](std::uint32_t of) { return static_cast<int>(of) / shrink; };
    const QRect part(side(x), side(y), side(width), side(height));
    if (whole.rect().contains(part)) {
        finish(whole.copy(part));
    }
}

void Reply::finish(QImage picture)
{
    if (picture.isNull()) {
        return;
    }
    m_shown->keep(m_address, picture);
    m_picture.addResult(std::move(picture));
}

void Reply::finishPixels(std::uint32_t width, std::uint32_t height,
                         ::rust::Slice<const std::uint8_t> pixels)
{
    if (pixels.empty() || pixels.size() != std::size_t { 4 } * width * height) {
        return;
    }
    const QImage given(pixels.data(), static_cast<int>(width), static_cast<int>(height),
                       4 * static_cast<qsizetype>(width), QImage::Format_RGBA8888_Premultiplied);
    finish(given.copy());
}

void providePictures(QQmlEngine &engine, const QString &name, std::size_t memory,
                     ::rust::Box<Pictures> pictures)
{
    engine.addImageProvider(name, new PictureProvider(static_cast<qsizetype>(memory), std::move(pictures)));
}

} // namespace bathynomos::media

#include "hearth-shell/cover_provider.h"

#include <QtCore/QBuffer>
#include <QtCore/QRunnable>
#include <QtGui/QImageReader>

#include <cstddef>
#include <utility>

namespace hearth {

namespace {

// How many covers are read at the same time, those of stores apart.
constexpr int coversAtOnce = 4;

// Decoded no larger than needed to fill the size asked for.
QImage decoded(const ::rust::Vec<std::uint8_t> &file, const QSize &requestedSize)
{
    QByteArray bytes = QByteArray::fromRawData(reinterpret_cast<const char *>(file.data()),
                                               static_cast<qsizetype>(file.size()));
    QBuffer buffer(&bytes);
    QImageReader reader(&buffer);
    const QSize natural = reader.size();
    if (natural.isValid() && requestedSize.width() > 0 && requestedSize.height() > 0) {
        const QSize filling = natural.scaled(requestedSize, Qt::KeepAspectRatioByExpanding);
        if (filling.width() < natural.width()) {
            reader.setScaledSize(filling);
        }
    }
    return reader.read();
}

// Qt deletes it once it has finished.
class CoverResponse : public QQuickImageResponse, public QRunnable
{
public:
    CoverResponse(const Covers &covers, const QString &id, const QSize &requestedSize)
        : m_covers(covers)
        , m_id(id.toUtf8())
        , m_requestedSize(requestedSize)
    {
        setAutoDelete(false);
    }

    void run() override
    {
        const ::rust::Str id(m_id.constData(), static_cast<std::size_t>(m_id.size()));
        m_image = decoded(m_covers.file(id, *m_wish), m_requestedSize);
        Q_EMIT finished();
    }

    void cancel() override { m_wish->end(); }

    QQuickTextureFactory *textureFactory() const override
    {
        return QQuickTextureFactory::textureFactoryForImage(m_image);
    }

    QString errorString() const override
    {
        return m_image.isNull() ? QStringLiteral("no cover") : QString();
    }

private:
    const Covers &m_covers;
    const QByteArray m_id;
    const QSize m_requestedSize;
    QImage m_image;
    const ::rust::Box<CoverWish> m_wish = newCoverWish();
};

} // namespace

CoverProvider::CoverProvider(::rust::Box<Covers> covers)
    : m_covers(std::move(covers))
{
    m_threads.setMaxThreadCount(coversAtOnce);
    m_storeThreads.setMaxThreadCount(coversAtOnce);
}

CoverProvider::~CoverProvider()
{
    m_covers->close();
    m_threads.waitForDone();
    m_storeThreads.waitForDone();
}

QQuickImageResponse *CoverProvider::requestImageResponse(const QString &id,
                                                         const QSize &requestedSize)
{
    auto *response = new CoverResponse(*m_covers, id, requestedSize);
    const bool isOfStore = id.startsWith(QLatin1String("store/"));
    (isOfStore ? m_storeThreads : m_threads).start(response);
    return response;
}

} // namespace hearth

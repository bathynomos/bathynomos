#pragma once

#include <QtCore/QCache>
#include <QtCore/QFuture>
#include <QtCore/QMutex>
#include <QtCore/QPromise>
#include <QtCore/QSize>
#include <QtCore/QString>
#include <QtGui/QImage>
#include <QtQml/QQmlEngine>

#include <cstddef>
#include <cstdint>
#include <memory>

#include "rust/cxx.h"

namespace bathynomos::media {

struct Pictures;

// The last pictures that were read from files, so that a view that shows one again
// has it at once: Qt forgets nearly all those that are off the screen.
class Shown
{
public:
    // At most so many bytes.
    explicit Shown(qsizetype most) : m_pictures(most) {}

    qsizetype most() const { return m_pictures.maxCost(); }

    QImage find(const QString &address);
    void keep(const QString &address, const QImage &picture);

private:
    QMutex m_mutex;
    QCache<QString, QImage> m_pictures;
};

// Who waits for a picture, given from another thread. Destroyed before, the picture
// is missing.
class Reply
{
public:
    // The picture is given in this size, or larger to keep its proportions; an empty one
    // stands for its own.
    Reply(QString address, const QSize &size, std::shared_ptr<Shown> shown);
    ~Reply();

    QFuture<QImage> picture() const { return m_picture.future(); }
    bool wanted() const { return !m_picture.isCanceled(); }
    // Takes the file of a picture.
    void finishFile(::rust::Slice<const std::uint8_t> file);
    // The same for a part of a file, which others are parts of too.
    void finishPart(::rust::Slice<const std::uint8_t> sheet, std::uint32_t x, std::uint32_t y,
                    std::uint32_t width, std::uint32_t height);
    // Takes its pixels: red, green, blue and opacity, which the colours are already
    // multiplied by. In another number than the size asks for, the picture is missing.
    void finishPixels(std::uint32_t width, std::uint32_t height,
                      ::rust::Slice<const std::uint8_t> pixels);

private:
    void finish(QImage picture);

    QPromise<QImage> m_picture;
    QString m_address;
    QSize m_size;
    std::shared_ptr<Shown> m_shown;
};

// Has the engine find in `pictures` what is at `image://<name>/`, and keep up to `memory`
// bytes of those that come from files.
void providePictures(QQmlEngine &engine, const QString &name, std::size_t memory,
                     ::rust::Box<Pictures> pictures);

} // namespace bathynomos::media

#pragma once

#include "hearth-shell/src/bridge/host.cxx.h"

#include <QtCore/QThreadPool>
#include <QtQuick/QQuickImageProvider>

namespace hearth {

// The covers that are not files of the library, as "image://cover/<id>", which
// `Covers` reads. Some come over the network: each is read on a thread of its own, so that
// none keeps the others waiting.
class CoverProvider : public QQuickAsyncImageProvider
{
public:
    explicit CoverProvider(::rust::Box<Covers> covers);
    ~CoverProvider() override;

    QQuickImageResponse *requestImageResponse(const QString &id,
                                              const QSize &requestedSize) override;

private:
    ::rust::Box<Covers> m_covers;
    QThreadPool m_threads;
};

} // namespace hearth

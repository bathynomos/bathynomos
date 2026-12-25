#pragma once

#include "hearth-shell/src/bridge/host.cxx.h"

#include <QtCore/QThreadPool>
#include <QtQuick/QQuickImageProvider>

namespace hearth {

// The covers that are not files of the library, as "image://cover/<id>", which
// `Covers` reads. Those of stores, which may come over the network, have threads of their own:
// a server that does not answer keeps no other cover waiting.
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
    QThreadPool m_storeThreads;
};

} // namespace hearth

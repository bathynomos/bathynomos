#include "desktop.h"

#include <QtGui/QGuiApplication>
#include <QtGui/QIcon>
#include <QtGui/QScreen>

namespace bathynomos::companion {

void setWindowIcon(const QString &path)
{
    QGuiApplication::setWindowIcon(QIcon(path));
}

QSize room()
{
    return QGuiApplication::primaryScreen()->availableGeometry().size();
}

} // namespace bathynomos::companion

#include "window_icon.h"

#include <QtGui/QGuiApplication>
#include <QtGui/QIcon>

namespace bathynomos::companion {

void setWindowIcon(const QString &path)
{
    QGuiApplication::setWindowIcon(QIcon(path));
}

} // namespace bathynomos::companion

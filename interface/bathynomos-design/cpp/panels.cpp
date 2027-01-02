#include "panels.h"

#include <QtGui/QGuiApplication>
#include <QtGui/QScreen>

#include <algorithm>

namespace bathynomos {

double shorterSide(const QString &name)
{
    const QList<QScreen *> screens = QGuiApplication::screens();
    const auto screen = std::find_if(screens.begin(), screens.end(),
                                     [&name](const QScreen *candidate) { return candidate->name() == name; });
    if (screen == screens.end()) {
        return 0;
    }
    const QSizeF size = (*screen)->physicalSize();
    return std::min(size.width(), size.height());
}

} // namespace bathynomos

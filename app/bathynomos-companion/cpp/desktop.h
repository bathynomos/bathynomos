#pragma once

#include <QtCore/QSize>

#include "cxx-qt-lib/qstring.h"

namespace bathynomos::companion {

/// Shows the picture at `path` as the icon of every window of the app.
void setWindowIcon(const QString &path);

/// What the bars of the system leave of the main screen, where a window opens.
QSize room();

} // namespace bathynomos::companion

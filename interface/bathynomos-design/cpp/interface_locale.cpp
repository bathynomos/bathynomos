#include "bathynomos-design/interface_locale.h"

#include <QtCore/QChar>
#include <QtCore/QLocale>
#include <QtCore/QStringList>
#include <QtGui/QFontDatabase>

namespace bathynomos {

namespace {

QString hanTypeface(const QLocale &locale)
{
    switch (locale.language()) {
    case QLocale::Chinese:
        return locale.script() == QLocale::TraditionalHanScript ? QStringLiteral("Noto Sans CJK TC")
                                                                : QStringLiteral("Noto Sans CJK SC");
    case QLocale::Korean:
        return QStringLiteral("Noto Sans CJK KR");
    default:
        return QStringLiteral("Noto Sans CJK JP");
    }
}

} // namespace

void setLocale(const QLocale &locale)
{
    QLocale::setDefault(locale);
    QFontDatabase::setApplicationFallbackFontFamilies(QChar::Script_Han, { hanTypeface(locale) });
}

} // namespace bathynomos

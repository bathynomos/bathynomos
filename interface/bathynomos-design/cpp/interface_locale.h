#pragma once

class QLocale;

namespace bathynomos {

// Has the program write in `locale`: its formats, and the shapes of the Han
// characters, which differ between Japanese, Korean and the two Chinese.
void setLocale(const QLocale &locale);

} // namespace bathynomos

#pragma once

#include "rust/cxx.h"

#include <cstdint>

namespace bathynomos {

// The language of a locale, without its country, in itself and as it stands
// in a list: "Français"; with its script if asked: "简体中文". Throws if ICU has
// no names.
rust::String languageName(rust::Str locale, bool withScript);

// What orders `text` among others in a list that is of no language: the Latin
// letters come first. Throws if ICU has no order.
rust::Vec<std::uint8_t> sortKey(rust::Str text);

// Whether the locale counts the hours of the day twice from 1 to 12. Throws
// if ICU does not know.
bool twelveHourClock(rust::Str locale);

// Whether the locale writes the year of a date before its day and its month.
// Throws if ICU does not know.
bool yearFirst(rust::Str locale);

} // namespace bathynomos

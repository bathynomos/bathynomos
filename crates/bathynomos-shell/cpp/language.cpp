#include "bathynomos-shell/language.h"

#include <unicode/coll.h>
#include <unicode/dtptngen.h>
#include <unicode/locdspnm.h>
#include <unicode/locid.h>
#include <unicode/stringoptions.h>

#include <algorithm>
#include <iterator>
#include <memory>
#include <stdexcept>
#include <string>
#include <vector>

namespace bathynomos {

namespace {

void check(UErrorCode status, const char *what)
{
    if (U_FAILURE(status)) {
        throw std::runtime_error(std::string(what) + ": " + u_errorName(status));
    }
}

} // namespace

rust::String languageName(rust::Str locale, bool withScript)
{
    const icu::Locale own(std::string(locale).c_str());
    const std::unique_ptr<icu::LocaleDisplayNames> names(
        icu::LocaleDisplayNames::createInstance(own, ULDN_DIALECT_NAMES));
    if (!names) {
        throw std::runtime_error("no language names");
    }
    icu::UnicodeString name;
    if (withScript) {
        UErrorCode status = U_ZERO_ERROR;
        icu::Locale likely(own);
        likely.addLikelySubtags(status);
        check(status, "no likely script");
        names->localeDisplayName(icu::Locale(likely.getLanguage(), likely.getScript()), name);
    } else {
        names->languageDisplayName(own.getLanguage(), name);
    }
    // Some languages write their names without a capital, but not at the start of a line.
    name.toTitle(nullptr, own, U_TITLECASE_SENTENCES | U_TITLECASE_NO_LOWERCASE);
    std::string utf8;
    name.toUTF8String(utf8);
    return rust::String(utf8);
}

rust::Vec<std::uint8_t> sortKey(rust::Str text)
{
    UErrorCode status = U_ZERO_ERROR;
    const std::unique_ptr<icu::Collator> order(
        icu::Collator::createInstance(icu::Locale::getRoot(), status));
    check(status, "no order of names");
    const icu::UnicodeString name =
        icu::UnicodeString::fromUTF8(icu::StringPiece(text.data(), static_cast<std::int32_t>(text.size())));
    std::vector<std::uint8_t> key(static_cast<std::size_t>(order->getSortKey(name, nullptr, 0)));
    order->getSortKey(name, key.data(), static_cast<std::int32_t>(key.size()));
    rust::Vec<std::uint8_t> bytes;
    std::copy(key.begin(), key.end(), std::back_inserter(bytes));
    return bytes;
}

bool twelveHourClock(rust::Str locale)
{
    UErrorCode status = U_ZERO_ERROR;
    const std::unique_ptr<icu::DateTimePatternGenerator> generator(
        icu::DateTimePatternGenerator::createInstance(icu::Locale(std::string(locale).c_str()),
                                                      status));
    check(status, "no date patterns");
    const UDateFormatHourCycle cycle = generator->getDefaultHourCycle(status);
    check(status, "no hour cycle");
    return cycle == UDAT_HOUR_CYCLE_11 || cycle == UDAT_HOUR_CYCLE_12;
}

bool yearFirst(rust::Str locale)
{
    UErrorCode status = U_ZERO_ERROR;
    const std::unique_ptr<icu::DateTimePatternGenerator> generator(
        icu::DateTimePatternGenerator::createInstance(icu::Locale(std::string(locale).c_str()),
                                                      status));
    check(status, "no date patterns");
    const icu::UnicodeString pattern = generator->getBestPattern(u"yMMMMd", status);
    check(status, "no date pattern");
    return pattern.indexOf(u'y') < pattern.indexOf(u'd');
}

} // namespace bathynomos

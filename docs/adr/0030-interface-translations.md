# 0030: Interface translations with Qt Linguist, following the system locale

Status: accepted (2026-12-22)

## Context
The interface is written in English and must exist in other languages: French first, then the most spoken ones among players. The language is chosen at first boot and in Settings, and changes at once, without a restart ([lifecycle.md](../design/lifecycle.md#first-boot), [content.md](../design/content.md#language-and-region)). [ADR 0015](0015-text-is-a-client-surface.md) makes the system locale the only record of it. The strings are in QML, with a few in C++; the Rust state holds none, it publishes values that the view words. Several changes to the interface are in progress at any time, so a string without its translation must be found by a machine.

## Decision
- **Qt Linguist.** Strings are marked with `qsTr` and `tr`. `crates/bathynomos-shell/translations/bathynomos_<locale>.ts` holds the translations, in the format that Qt Linguist, Weblate and Crowdin open. The build compiles them with `lrelease`, and the shell's binary contains the result, so a console never lacks the file of a language it offers. The programs that take its place, the recovery client ([ADR 0015](0015-text-is-a-client-surface.md)) and the tests of the self-test drive ([ADR 0061](0061-a-drive-that-tests-a-machine.md)), have their own, `crates/bathynomos-recovery/translations/recovery_<locale>.ts` and `crates/bathynomos-self-test/translations/self-test_<locale>.ts`, in the same languages.
- **A language is a file.** The build lists the files, and the shell offers one language for each; the image's build installs the locale of each. Adding one touches no code.
- **Whole sentences, with values in them.** A string is never assembled from translated pieces, since the order of words changes between languages. Numbers that can pass a thousand are written `%L1` or `%Ln`, in the digits and grouping of the locale. Times and dates come from ICU's patterns for the locale.
- **Translators read comments, not code.** A `//:` comment above a string says what it means where the English alone does not, and what each value is.
- **Plural forms** go through `%n` (`qsTr("%Ln games", "", count)`), never through a comparison with 1: each language has its own number of forms. `bathynomos_en_GB.ts` holds the English forms and nothing else.
- **The check.** `cargo xtask translations check`, in CI, extracts the strings with `lupdate` and fails when a file differs from the sources, when a string has no translation, when a translation does not show the same values (`%1`, `%n`), when a string has values other than the count of a plural and no comment, or when these programs are not in the same languages. A change to a string therefore carries its translations. The files have no line numbers, so that moving code does not change them.
- **Shared with the applications.** The `bathynomos-linguist` crate compiles and checks the files of any program laid out as the shell is. An application of BathynomOS in a repository of its own depends on it at a pinned revision, as on `bathynomos-design`, so there is one check.
- **The system locale decides, live.** The shell reads localed's `Locale` at startup and follows its changes. Setting the language means calling localed; the interface changes because the locale did, whoever changed it. On a change the shell replaces the translation and the default locale, which sets the formats of the time and the date, then has the QML engine evaluate every translated string again.
- **Until a language is chosen, the firmware's stands for it** (2026-12-25): on a new console the system locale is empty or `C`, and the shell and the recovery client read the language chosen in the firmware's setup, the UEFI variable `PlatformLang`, instead. Only the player's choice is written.
- **Adding a language** starts from a copy of `bathynomos_en_GB.ts`, of `recovery_en_GB.ts` and of `self-test_en_GB.ts`, under the name of its locale, which its `language` attribute gives too; `cargo xtask translations update` then brings in every string.
- **One region per language**: English is `en_GB`, French `fr_FR` and Portuguese `pt_BR`. A locale of another region gets the translation of its language and these formats. A locale without a translation gets English, as does a string without one.
- **Chinese is written in two scripts**, so it has two translations: `zh_CN` in simplified characters, which Singapore reads too, and `zh_TW` in traditional ones, which Hong Kong and Macao read. In the list of languages, which is in the order of the names, each is named by its script. Another language with two translations would be named the same way.
- **The languages** (2026-12-28), besides English and French: German, Spanish, Italian, Brazilian Portuguese, Dutch, Polish, Czech, Swedish, Turkish, Russian, Ukrainian, Japanese, Korean and Chinese in both scripts. They were translated by machine from the English and the French together and corrected by a second pass; no native speaker has read them yet.
- **The date editor follows the order of the locale**: the year first in Chinese, Japanese and Korean, the day first elsewhere.
- **One font for Chinese, Japanese and Korean**, Noto Sans CJK in the weight of the interface. The same character is drawn differently in each of these languages, so the shell and its clients ask first for the family of the language in use.
- **Every text of the shell is measured in every language.** English and French, which are written with each change, are measured at every interface size in CI. The others are measured at the largest size, where a text is the most likely not to fit, each night on `main` by the workflow `Translations`, which opens an issue when one does not; run it by hand on a branch that changes many texts.
- **The image contains the glibc locales** of these languages, because localed refuses a locale that is not installed.

## Alternatives rejected
- **gettext**: a second extraction tool and a runtime library beside the ones Qt already has; QML needs a wrapper to use it.
- **Fluent**: better for agreement and gender, but QML has no binding for it, and its strings are named by keys, which moves the English text out of the views.
- **Text in the Rust state**: the state machine would depend on the language, and its tests on the wording.
- **Reading `LANG` from the environment**: the user manager keeps the value of its own start, so a shell that restarts after a change would come back in the previous language.
- **Files of translations beside the binary**: a path to configure and a file that may be missing, to save a few kilobytes.

## Consequences
- The build needs `lrelease` and the check `lupdate`, both from Qt's tools (`qt6-tools` in the image's build).
- Every pull request that changes a string touches the `.ts` files. Conflicts are resolved by keeping both sides and running `cargo xtask translations update`.
- The captures of `cargo xtask shell-screens` switch to French before a game plays, so its layout checks also run on the longer strings.
- The last-resort sentence of [ADR 0015](0015-text-is-a-client-surface.md) stays in English.

## After the beta
Each is added with the first languages that need it; nothing above rules it out.
- **Digits of other scripts** in the minutes of a duration, which are padded to two digits in the shell.
- **A translation service** such as Weblate, which writes the `.ts` files. A pull request then needs only the English text and its comments, and the check asks for complete files at a release.
- **A pseudo-translation**, accented, in the captures: it finds a string that was never marked.
- **Typing in Cyrillic, Chinese, Japanese and Korean**: the on-screen keyboard has Latin letters alone ([keyboard.md](../design/keyboard.md)).
- **Arabic, right to left**: the image has no font for it, Qt Quick mirrors anchors and rows (`LayoutMirroring`), and the state machine must exchange left and right with them. Views use anchors and rows, not horizontal coordinates, so that they can be mirrored.
- **A second region of a language in the same script**, such as Portuguese of Portugal: the files are named by locale, but the list names a language by its script alone.

## What would change it
A language whose sentences need more than plural forms, or a part of the interface that is not Qt.

# Licences of what the app for Linux brings beside Qt and its crates

`linux.py` copies both folders into the app. The libraries of X11 have their texts where the system that builds the app keeps them.

- `icu`: ICU 73.2, which the Qt Company builds with Qt, from `icu4c/LICENSE` of [unicode-org/icu](https://github.com/unicode-org/icu/tree/release-73-2).
- `appimage-runtime`: what the [runtime](https://github.com/AppImage/type2-runtime/tree/20251108) of the AppImage is linked from: its own code, libfuse 3.15.0, squashfuse 0.5.2, and musl, zstd, zlib and mimalloc of Alpine Linux 3.21.

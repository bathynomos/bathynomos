#!/usr/bin/env python3
"""Puts the app for Linux in a folder that does not exist yet, with the parts of Qt that it uses:

    tools/app/linux.py <folder with the programs> <folder>

qmake, in PATH or named by QMAKE as for the build, says where Qt is.
"""

import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
APP = "bathynomos-companion"
PROGRAMS = [APP, "bathynomos-prepare-disc"]
PAGES = ["app/bathynomos-companion/qml", "interface/bathynomos-gnome-style/qml"]
# The styles that the app has on other systems, or never.
OTHER_STYLES = ["FluentWinUI3", "Fusion", "Imagine", "Material", "Universal"]
PLUGINS = [
    "iconengines/libqsvgicon.so",
    "imageformats/libqjpeg.so",
    "imageformats/libqsvg.so",
    "platforminputcontexts",
    "platforms/libqwayland.so",
    "platforms/libqxcb.so",
    "platformthemes/libqxdgdesktopportal.so",
    "wayland-decoration-client",
    "wayland-graphics-integration-client",
    "wayland-shell-integration",
    "xcbglintegrations",
]
# What Qt uses of X11 that not every desktop installs.
RARE = re.compile(r"libxcb-(cursor|icccm|image|keysyms|render-util|shape|util|xkb)\.so|libxkbcommon-x11\.so")
MODULES = ["qtbase", "qtdeclarative", "qtsvg", "qtwayland"]


def copy(source: Path, target: Path) -> None:
    target.parent.mkdir(parents=True, exist_ok=True)
    if source.is_dir():
        shutil.copytree(source, target, ignore=shutil.ignore_patterns("*.debug"))
    else:
        shutil.copy(source, target)


def read(*command: str | Path, **options) -> str:
    """What `command` writes."""
    return subprocess.run(command, check=True, stdout=subprocess.PIPE, text=True, **options).stdout


def libraries(files: list[Path], qt: Path) -> dict[str, Path]:
    """Where the system finds each library that `files` need, those that these need included."""
    found = {}
    environment = os.environ | {"LD_LIBRARY_PATH": str(qt / "lib")}
    for file in files:
        listed = read("ldd", file, env=environment)
        if missing := re.findall(r"(\S+) => not found", listed):
            sys.exit(f"{file} needs {', '.join(missing)}")
        found |= {name: Path(path) for name, path in re.findall(r"(\S+) => (/\S+)", listed)}
    return found


def main() -> None:
    built, folder = (Path(argument).resolve() for argument in sys.argv[1:])
    qt = Path(read(os.environ.get("QMAKE", "qmake"), "-query", "QT_INSTALL_PREFIX").strip())
    folder.mkdir()

    for program in PROGRAMS:
        copy(built / program, folder / "bin" / program)
        read("strip", folder / "bin" / program)
    (folder / "bin/qt.conf").write_text("[Paths]\nPrefix=..\nQmlImports=qml\n")

    scan = [qt / "libexec/qmlimportscanner", "-importPath", qt / "qml"]
    for pages in PAGES:
        scan += ["-rootPath", ROOT / pages]
    for module in json.loads(read(*scan)):
        if "path" not in module or set(OTHER_STYLES) & set(module["name"].split(".")):
            continue
        source = Path(module["path"])
        target = folder / "qml" / source.relative_to(qt / "qml")
        for file in source.iterdir():
            # A folder in it is another module, which the list names if the app uses it.
            if file.is_file() and file.suffix not in (".debug", ".qmltypes"):
                copy(file, target / file.name)

    for plugin in PLUGINS:
        copy(qt / "plugins" / plugin, folder / "plugins" / plugin)
    files = [*(folder / "bin").glob("bathynomos-*"), *folder.rglob("*.so")]
    for name, path in libraries(files, qt).items():
        if path.is_relative_to(qt):
            if not name.startswith(("libQt6", "libicu")):
                sys.exit(f"{name} comes with Qt, and its licence is in neither its lists nor licenses/")
            copy(path, folder / "lib" / name)
        elif RARE.match(name):
            copy(path, folder / "lib" / name)
            package = read("dpkg-query", "--search", path.resolve()).split(":")[0]
            copy(Path("/usr/share/doc", package, "copyright"), folder / "licenses" / package / "copyright")

    for texts in ("icu", "appimage-runtime"):
        copy(HERE / "licenses" / texts, folder / "licenses" / texts)
    for module in MODULES:
        copy(next(qt.glob(f"sbom/{module}-*[0-9].spdx")), folder / "licenses/qt" / f"{module}.spdx")


if __name__ == "__main__":
    main()

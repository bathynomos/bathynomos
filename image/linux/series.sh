
# What follows is added to Arch's recipe by image/linux/build.sh, of BathynomOS (ADR 0045).
# shellcheck shell=bash disable=SC2034,SC2154 # makepkg reads these, and the recipe sets others.
pkgrel=$pkgrel.1
export KBUILD_BUILD_HOST=bathynomos
export KBUILD_BUILD_USER=bathynomos

# The recipe applies every patch among its sources.
for _patch in "$startdir"/*.patch; do
  source+=("${_patch##*/}")
  b2sums+=(SKIP)
  sha256sums+=(SKIP)
done

# The image has neither the headers nor the documentation.
pkgname=(linux)
build() {
  cd "$_srcname" || return
  make all
}

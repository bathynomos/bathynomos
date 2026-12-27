#!/bin/bash
# Collects the licence texts of the sources that a version of Proton is built
# from, and of Wine's Mono and Gecko, which it takes already built: licenses.sh <tag>
# <commit> <version of Mono> <version of Gecko> <directory>. Called by install.sh.
#
# Proton's own list, the LICENSE of its package, leaves out several components.
# Every file named as a licence text is taken from the components Hearth
# installs, at the commits this version records. A commit fixes the texts, so
# nothing else pins them.
set -euo pipefail
shopt -s inherit_errexit

tag=$1
commit=$2
mono_version=$3
gecko_version=$4
directory=$5

components=(OpenXR-SDK dav1d dxvk-igdext ffmpeg fonts/liberation-fonts graphene
    gst-orc gst-plugins-rs gstreamer libsoup openvr protonfixes vkd3d wine)
# Those whose build takes in other repositories, which they record in turn. The
# other components record only tests and tools.
composed=(dxvk dxvk-nvapi extras/dxvk-sarek vkd3d-proton)
# The same for Wine's Mono, without its tests and the compiler that builds it, and for
# Mono itself, whose other repositories hold its tools, its tests and a garbage collector
# that Wine's build turns off.
mono_components=(FNA.NetStub mono monoDX winforms winforms-datavisualization wpf)
mono_composed=(FNA)
mono_libraries=(external/aspnetwebstack external/cecil external/corefx external/corert
    external/ikvm external/rx)
names='(^|/)(licen[cs]es?|copying|copyrights?|notices?|patents|readme\.ijg)([.-][^/]*)?$'
not_texts='\.(cs|dict|rtf|xml)$'

# In place of an array of paths: every one of them.
# shellcheck disable=SC2034
all=()

work=$(mktemp --directory)
trap 'rm -rf "$work"' EXIT

# Fetches $2, a reference or a commit, of the repository $1, without its files,
# into the new directory $3, and copies its licence texts to $4.
collect() {
    git init --quiet "$3"
    git -C "$3" remote add origin "$1"
    git -C "$3" fetch --quiet --depth 1 --filter=blob:none origin "$2"
    git -C "$3" read-tree FETCH_HEAD
    if ! git -C "$3" ls-files | grep --extended-regexp --ignore-case "$names" \
        | grep --extended-regexp --invert-match "$not_texts" > "$3/.git/texts"; then
        echo "no licence text in $1" >&2
        return 1
    fi
    git -C "$3" --literal-pathspecs checkout-index --stdin < "$3/.git/texts"
    mkdir -p "$4"
    (cd "$3" && xargs --delimiter='\n' cp --parents --target-directory="$4" < .git/texts)
}

# Collects the texts of the repositories that the one in $1 records, into $2:
# those at the paths named from $4 on, or all of them. Goes on with those that they
# record, at the paths that the array $3 names, or at all of them.
collect_components() {
    local source=$1 target=$2 mode revision stage path name url
    local -n followed=$3
    shift 3
    [ -n "$(git -C "$source" ls-files .gitmodules)" ] || return 0
    git -C "$source" checkout-index --force .gitmodules
    git -C "$source" submodule --quiet init
    git -C "$source" ls-files --stage "$@" > "$source/.git/components"
    while read -r mode revision stage path; do
        [ "$mode" = 160000 ] || continue
        name=$(git -C "$source" config --file .gitmodules --name-only --get-regexp '\.path$' "^$path\$")
        url=$(git -C "$source" config "${name%.path}.url")
        collect "$url" "$revision" "$source/$path.git" "$target/$path"
        if [ -z "${followed[*]}" ] || [[ " ${followed[*]} " = *" $path "* ]]; then
            collect_components "$source/$path.git" "$target/$path" all
        fi
    done < "$source/.git/components"
}

# Not in the image (install.sh).
left_out=lsteamclient

proton="$work/proton"
collect https://github.com/CachyOS/proton-cachyos.git "refs/tags/$tag" "$proton" "$directory"
test "$(git -C "$proton" rev-parse 'FETCH_HEAD^{commit}')" = "$commit"
collect_components "$proton" "$directory" composed "${components[@]}" "${composed[@]}"
rm -r "${directory:?}/$left_out"

mono="$work/mono"
collect https://github.com/wine-mono/wine-mono.git "refs/tags/wine-mono-$mono_version" "$mono" \
    "$directory/wine-mono"
collect_components "$mono" "$directory/wine-mono" mono_composed \
    "${mono_components[@]}" "${mono_composed[@]}"
collect_components "$mono/mono.git" "$directory/wine-mono/mono" all "${mono_libraries[@]}"

# Gecko has all of its texts in one page, which its own archive packs in a way that
# only it reads.
gecko="$work/gecko"
page=toolkit/content/license.html
git init --quiet "$gecko"
git -C "$gecko" remote add origin https://gitlab.winehq.org/wine/wine-gecko.git
git -C "$gecko" fetch --quiet --depth 1 --filter=blob:none origin \
    "refs/tags/wine-gecko-$gecko_version"
git -C "$gecko" show "FETCH_HEAD:$page" > "$work/license.html"
install -D --mode=0644 "$work/license.html" "$directory/wine-gecko/license.html"

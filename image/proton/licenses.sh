#!/bin/bash
# Collects the licence texts of the sources that a version of Proton is built
# from, and of Wine's Mono and Gecko, which it takes already built: licenses.sh <tag>
# <commit> <version of Mono> <version of Gecko> <directory>. Called by install.sh.
#
# Proton's own list, the LICENSE of its package, leaves out several components.
# Every file named as a licence text is taken from the components BathynomOS
# installs, at the commits this version records. A commit fixes the texts, so
# nothing else pins them.
#
# Those of Mono and of Gecko, to raise with their versions, and that of Roslyn 3.9, the
# compilers that Mono takes already built, without their texts.
set -euo pipefail
shopt -s inherit_errexit

tag=$1
commit=$2
mono_version=$3
gecko_version=$4
directory=$5
mono_commit=17dd911a3ea04f21d7e4a8dcbff580ad520607eb
gecko_commit=557ea0c2e9f9ebd621323b3dbfbdd18c2528759c
roslyn_commit=db94f4cc8c78a7cd8cf9cfdae091158d2ba9d974

components=(OpenXR-SDK dav1d dxvk-igdext ffmpeg fonts/liberation-fonts graphene
    gst-orc gst-plugins-rs gstreamer libsoup openvr protonfixes vkd3d wine)
# Those whose build takes in other repositories, which they record in turn. The
# other components record only tests and tools.
composed=(dxvk dxvk-nvapi extras/dxvk-sarek vkd3d-proton)
# The same for Wine's Mono, without its tests and the compiler that builds it, and for
# Mono itself: the others hold its tests, what builds it, and a garbage collector that
# Wine's build turns off.
mono_components=(FNA.NetStub mono monoDX winforms winforms-datavisualization wpf)
mono_composed=(FNA)
mono_libraries=(external/aspnetwebstack external/binary-reference-assemblies
    external/boringssl external/cecil external/corefx external/corert external/ikvm
    external/linker external/nuget-buildtasks external/rx)
names='(^|/)(licen[cs]es?|copying|copyrights?|notices?|patents|readme\.ijg|third-?party-?notices)([.-][^/]*)?$'
not_texts='(^|/)[Tt]ests?/|\.(c|cs|dat|dict|rtf|xml)$'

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

# Fails unless what was fetched in the repository $1 is the commit $2.
check() {
    local fetched
    fetched=$(git -C "$1" rev-parse 'FETCH_HEAD^{commit}')
    if [ "$fetched" != "$2" ]; then
        echo "$(git -C "$1" remote get-url origin) has $fetched, not $2" >&2
        return 1
    fi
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
check "$proton" "$commit"
collect_components "$proton" "$directory" composed "${components[@]}" "${composed[@]}"
rm -r "${directory:?}/$left_out"

mono="$work/mono"
collect https://github.com/wine-mono/wine-mono.git "refs/tags/wine-mono-$mono_version" "$mono" \
    "$directory/wine-mono"
check "$mono" "$mono_commit"
collect_components "$mono" "$directory/wine-mono" mono_composed \
    "${mono_components[@]}" "${mono_composed[@]}"
collect_components "$mono/mono.git" "$directory/wine-mono/mono" all "${mono_libraries[@]}"
collect https://github.com/dotnet/roslyn.git "$roslyn_commit" "$work/roslyn" \
    "$directory/wine-mono/mono/external/roslyn"

# ikdasm has its licences only at the top of its files: that of its author, and that of
# what comes from Mono.
ikdasm="$work/ikdasm"
git init --quiet "$ikdasm"
git -C "$ikdasm" fetch --quiet --depth 1 --filter=blob:none https://github.com/mono/ikdasm.git \
    "$(git -C "$mono/mono.git" rev-parse FETCH_HEAD:external/ikdasm)"
mkdir "$directory/wine-mono/mono/external/ikdasm"
for file in Program.cs TableDumper.cs; do
    git -C "$ikdasm" show "FETCH_HEAD:$file" | sed '/^using /,$d'
done > "$directory/wine-mono/mono/external/ikdasm/NOTICE"

# Gecko has all of its texts in one page, which its own archive packs in a way that
# only it reads. Its build cuts the page to its options, on the lines that start with #:
# all of it is kept.
gecko="$work/gecko"
page=toolkit/content/license.html
git init --quiet "$gecko"
git -C "$gecko" remote add origin https://gitlab.winehq.org/wine/wine-gecko.git
git -C "$gecko" fetch --quiet --depth 1 --filter=blob:none origin \
    "refs/tags/wine-gecko-$gecko_version"
check "$gecko" "$gecko_commit"
git -C "$gecko" show "FETCH_HEAD:$page" | sed '/^#/d' > "$work/license.html"
install -D --mode=0644 "$work/license.html" "$directory/wine-gecko/license.html"

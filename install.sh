#!/bin/bash
set -euo pipefail

repo=eli0shin/horde
release_url=${HORDE_RELEASE_URL:-https://api.github.com/repos/$repo/releases/latest}
download_url=${HORDE_DOWNLOAD_URL:-https://github.com/$repo/releases/download}
bin=${HORDE_BIN_DIR:-$HOME/.local/bin}
mode=${HORDE_UPDATE:-install}
stage_dir=${HORDE_STAGE_DIR:-}

say() { printf '%s\n' "$*"; }
fail() {
    say "horde: $*" >&2
    exit 1
}

case $mode in
    install) ;;
    stage | swap)
        [[ -n ${HORDE_VERSION:-} && -n $stage_dir ]] ||
            fail "HORDE_UPDATE=$mode needs HORDE_VERSION and HORDE_STAGE_DIR"
        ;;
    *) fail "HORDE_UPDATE is \"$mode\": stage, swap or unset" ;;
esac

if ! os=$(uname -s 2>/dev/null) || ! arch=$(uname -m 2>/dev/null); then
    fail "needs uname, which every system ships; it isn't on PATH"
fi
platform=
machine="$os/$arch"
if [[ $os == Darwin ]] &&
    [[ $arch == arm64 || $(sysctl -n hw.optional.arm64 2>/dev/null || true) == 1 ]]; then
    platform=macos
elif [[ $os == Linux && $arch == x86_64 ]]; then
    if [[ $(ldd --version 2>&1 || true) == *musl* ]]; then
        machine="$machine (musl)"
    else
        platform=linux
    fi
fi
if [[ -z $platform ]]; then
    if [[ $mode == install ]]; then
        say "horde: macOS on Apple silicon and Linux on x86_64 only; skipping install on $machine."
        exit 0
    fi
    fail "Horde runs on macOS on Apple silicon and Linux on x86_64 only; there's no build for $machine"
fi
if [[ $platform == macos ]]; then
    for tool in curl shasum hdiutil ditto codesign plutil; do
        command -v "$tool" >/dev/null 2>&1 || fail "needs $tool, which macOS ships; it isn't on PATH"
    done
    apps=${HORDE_APP_DIR:-$HOME/Applications}
    old_apps=${HORDE_OLD_APP_DIR:-/Applications}
    bundle=Horde.app
else
    for tool in curl sha256sum tar; do
        command -v "$tool" >/dev/null 2>&1 || fail "needs $tool; it isn't on PATH"
    done
    data=${XDG_DATA_HOME:-$HOME/.local/share}
    apps=${HORDE_APP_DIR:-$data}
    bundle=horde
fi

binary_in() {
    if [[ $platform == macos ]]; then
        printf '%s\n' "$1/Contents/MacOS/horde"
    else
        printf '%s\n' "$1/bin/horde"
    fi
}

sha256() {
    if [[ $platform == macos ]]; then
        shasum -a 256 "$1" | awk '{ print $1 }'
    else
        sha256sum "$1" | awk '{ print $1 }'
    fi
}

moved_out=
left_old=
tmp=$(mktemp -d "${TMPDIR:-/tmp}/horde-install.XXXXXX")
mount=$tmp/mount
partial=
cleanup() {
    if [[ -d $mount ]]; then hdiutil detach "$mount" -quiet -force 2>/dev/null || true; fi
    if [[ -n $partial ]]; then rm -rf "$partial"; fi
    rm -rf "$tmp"
}
trap cleanup EXIT

github_token() {
    [[ $release_url == https://api.github.com/* ]] || return 0
    command -v gh >/dev/null 2>&1 || return 0
    local token
    token=$(GH_PROMPT_DISABLED=1 GH_NO_UPDATE_NOTIFIER=1 gh auth token --hostname github.com 2>/dev/null) ||
        return 0
    if [[ $token =~ ^[[:graph:]]+$ ]]; then printf '%s\n' "$token"; fi
}

read_release() {
    local token status=0
    token=$(github_token)
    if [[ -n $token ]]; then
        printf 'Authorization: Bearer %s\n' "$token" |
            curl -fsSL -H 'Accept: application/vnd.github+json' -H @- "$release_url" -o "$tmp/release.json" ||
            status=$?
        [[ $status == 22 ]] || return "$status"
    fi
    curl -fsSL -H 'Accept: application/vnd.github+json' "$release_url" -o "$tmp/release.json"
}

version=${HORDE_VERSION:-}
if [[ -z $version ]]; then
    read_release || fail "can't read the latest release from $release_url"
    if [[ $platform == macos ]]; then
        tag=$(plutil -extract tag_name raw -o - "$tmp/release.json" 2>/dev/null) ||
            fail "the latest release at $release_url has no tag_name"
    else
        tag=$(tr -d '\n' <"$tmp/release.json" |
            sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p')
        [[ -n $tag ]] || fail "the latest release at $release_url has no tag_name"
    fi
    version=${tag#v}
fi
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]] || fail "\"$version\" isn't a version"

if [[ $platform == macos ]]; then
    name=horde-$version-macos.dmg
    checked="a validly signed Horde $version"
else
    name=horde-$version-linux-x86_64.tar.gz
    checked="Horde $version"
fi
app=$apps/$bundle
installed=$(binary_in "$app")

is_version() {
    local binary
    binary=$(binary_in "$1")
    [[ -x $binary ]] || return 1
    [[ $("$binary" --version 2>/dev/null || true) == "horde $version" ]] || return 1
    if [[ $platform == macos ]]; then
        codesign --verify --deep --strict "$1" 2>/dev/null
    else
        [[ -f $1/share/applications/com.eli0shin.horde.desktop ]]
    fi
}

download() {
    say "Downloading Horde $version..."
    curl -fsSL "$download_url/v$version/$name" -o "$tmp/$name" ||
        fail "can't download $name from $download_url/v$version (a new release's build takes a few minutes; try again then)"
    curl -fsSL "$download_url/v$version/$name.sha256" -o "$tmp/$name.sha256" ||
        fail "can't download $name.sha256 from $download_url/v$version"

    local want have
    want=$(awk 'NR == 1 { print $1 }' "$tmp/$name.sha256")
    [[ $want =~ ^[0-9a-f]{64}$ ]] || fail "$name.sha256 holds no SHA-256"
    have=$(sha256 "$tmp/$name")
    [[ $have == "$want" ]] ||
        fail "$name doesn't match its checksum (got $have, expected $want): the download is damaged; nothing was installed"

    if [[ $platform == linux ]]; then
        local unpacked=$tmp/unpacked
        rm -rf "$unpacked"
        mkdir -p "$unpacked"
        tar -xzf "$tmp/$name" -C "$unpacked" || fail "can't unpack $name"
        [[ $(ls -A "$unpacked") == horde ]] || fail "$name holds more than a horde folder"
        is_version "$unpacked/horde" || fail "horde in $name isn't $checked"
        mv "$unpacked/horde" "$1" || fail "can't move horde out of $name"
        return
    fi
    mkdir -p "$mount"
    hdiutil attach "$tmp/$name" -readonly -nobrowse -noautoopen -mountpoint "$mount" -quiet ||
        fail "can't open $name"
    [[ -d $mount/Horde.app ]] || fail "$name has no Horde.app"
    is_version "$mount/Horde.app" ||
        fail "Horde.app in $name isn't $checked"
    ditto "$mount/Horde.app" "$1" || fail "can't copy Horde.app out of $name"
    if hdiutil detach "$mount" -quiet 2>/dev/null; then rmdir "$mount"; fi
}

swap() {
    mkdir -p "$apps" || fail "can't create $apps"
    [[ -w $apps ]] || fail "can't write to $apps; set HORDE_APP_DIR to a folder you can"
    rm -rf "$app.new" "$app.old"
    mv "$1" "$app.new" || fail "can't move $bundle into $apps"
    if [[ -e $app ]]; then mv "$app" "$app.old"; fi
    mv "$app.new" "$app"
    rm -rf "$app.old"
    if [[ $platform == macos ]]; then
        codesign --verify --strict "$app" || fail "$app isn't validly signed after the move"
        /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$app" ||
            true
    else
        desktop_entry
    fi
    say "Installed Horde $version at $app."
}

desktop_entry() {
    local entries=$data/applications icons=$data/icons/hicolor/scalable/apps
    local entry=$app/share/applications/com.eli0shin.horde.desktop
    mkdir -p "$entries" "$icons" || fail "can't create $entries and $icons"
    if ! awk -v exec="$installed" '/^Exec=/ { print "Exec=\"" exec "\""; next } { print }' "$entry" \
        >"$entries/com.eli0shin.horde.desktop.new" ||
        ! mv "$entries/com.eli0shin.horde.desktop.new" "$entries/com.eli0shin.horde.desktop"; then
        fail "can't write $entries/com.eli0shin.horde.desktop"
    fi
    cp "$app/share/icons/hicolor/scalable/apps/com.eli0shin.horde.svg" "$icons/" ||
        fail "can't copy the icon into $icons"
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database -q "$entries" 2>/dev/null || true
    fi
}

remove_old_app() {
    [[ $platform == macos ]] || return 0
    local old=$old_apps/$bundle aside
    [[ -e $old ]] || return 0
    [[ $(cd "$old_apps" && pwd -P) != "$(cd "$apps" && pwd -P)" ]] || return 0
    aside=$old_apps/.$bundle.removing.$$
    if mv "$old" "$aside" 2>/dev/null; then
        moved_out=1
        if rm -rf "$aside" 2>/dev/null; then
            say "Removed the older copy at $old."
            return
        fi
        say "horde: removing the older copy at $old needs sudo for some of it; what's left is at $aside (sudo rm -rf '$aside')" >&2
        return
    fi
    left_old=1
    say "horde: left the older copy at $old in place: removing it needs sudo (sudo rm -rf '$old')" >&2
}

has_restart() {
    local major minor patch
    IFS=. read -r major minor patch <<<"${version%%-*}"
    ((major > 0 || minor > 2 || (minor == 2 && patch > 1)))
}

link_command() {
    mkdir -p "$bin" || fail "can't create $bin"
    local command
    for command in horde herdr-frontend; do
        if [[ -d $bin/$command && ! -L $bin/$command ]]; then
            fail "can't link $bin/$command: it's a folder"
        fi
    done
    for command in horde herdr-frontend; do
        ln -sfn "$installed" "$bin/$command"
    done
    say "Linked $bin/horde and $bin/herdr-frontend."
}

case $mode in
    stage)
        staged=$stage_dir/$version
        if is_version "$staged/$bundle"; then
            say "Horde $version is downloaded already."
        else
            mkdir -p "$stage_dir" || fail "can't create $stage_dir"
            partial=$(mktemp -d "$stage_dir/.partial.XXXXXX")
            download "$partial/$bundle"
            rm -rf "$staged"
            mv "$partial" "$staged" || fail "can't move the download into $staged"
            partial=
            say "Downloaded Horde $version to $staged."
        fi
        for other in "$stage_dir"/*; do
            if [[ $other != "$staged" && -d $other ]]; then rm -rf "$other"; fi
        done
        exit 0
        ;;
    swap)
        staged=$stage_dir/$version/$bundle
        is_version "$staged" || fail "$staged isn't $checked; download it again"
        swap "$staged"
        rm -rf "${staged%/*}"
        if [[ $platform == macos ]]; then
            remove_old_app
            link_command
        fi
        exit 0
        ;;
esac

replaced=
if is_version "$app"; then
    say "Horde $version is already installed at $app."
    if [[ $platform == linux ]]; then desktop_entry; fi
else
    download "$tmp/$bundle"
    swap "$tmp/$bundle"
    replaced=1
fi
remove_old_app

link_command
case ":$PATH:" in
    *":$bin:"*) ;;
    *)
        say ""
        say "$bin is not on PATH. Add it to your shell's profile to use the horde command:"
        say "  export PATH=\"$bin:\$PATH\""
        ;;
esac

if [[ $platform == macos ]]; then old_app=$apps/herdr-frontend.app; else old_app=$apps/herdr-frontend; fi
old_config=${XDG_CONFIG_HOME:-$HOME/.config}/herdr-frontend
old_state=${XDG_STATE_HOME:-$HOME/.local/state}/herdr-frontend
if [[ -e $old_app || -e $old_config || -L $old_config || -e $old_state ]]; then
    say ""
    say "herdr-frontend is now Horde. Quit herdr-frontend, then run \`horde migrate\` once to move its"
    say "settings and state to Horde's folders and remove the old app."
fi

have_core=
IFS=: read -r -a path_dirs <<<"$PATH"
for dir in "${path_dirs[@]}" "$HOME/.local/bin" /opt/homebrew/bin /usr/local/bin \
    "$HOME/.local/share/mise/shims" "$HOME/.nix-profile/bin" "$HOME/.cargo/bin" \
    "$HOME/.local/share/herdr-core/current/Contents/MacOS"; do
    for core in "$dir/herdr-core" "$dir/hc"; do
        if [[ -x $core && ! -d $core ]] && [[ $("$core" --version 2>/dev/null || true) == hc\ * ]]; then
            have_core=$core
            break 2
        fi
    done
done
if [[ -z $have_core ]]; then
    say ""
    say "Horde needs herdr-core (hc), which isn't installed. Install it with:"
    say "  curl -fsSL https://releases.herdr.dev/core/install.sh | sh"
    say "Horde starts it when it opens."
fi

if [[ -n $moved_out || -n $replaced ]] && "$installed" status >/dev/null 2>&1; then
    say ""
    if [[ -n $moved_out ]]; then
        if ! has_restart || ! "$installed" restart; then
            say "Quit and reopen Horde to run $version from $app."
        fi
    elif [[ -n $left_old ]]; then
        say "A Horde window is open on the version it started with: quit it and open Horde"
        say "from $app to run $version."
    else
        say "A Horde window is open on the version it started with: \`horde update\`"
        say "restarts it on $version (or quit and reopen it)."
    fi
fi

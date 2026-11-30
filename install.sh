#!/bin/bash
# Installs herdr-frontend from its latest GitHub release:
#
#   curl -fsSL https://raw.githubusercontent.com/eli0shin/herdr-frontend/main/install.sh | bash
#
# On an Apple silicon Mac it downloads herdr-frontend-<version>-macos.dmg and its .sha256, checks
# the checksum, copies herdr-frontend.app out of the .dmg into ~/Applications (no sudo, the place
# `just install` uses), removes an older install's /Applications/herdr-frontend.app where it may,
# and links the herdr-frontend command into ~/.local/bin (docs/release.md "Installing and
# updating"). On Linux
# (x86_64, glibc) it downloads herdr-frontend-<version>-linux-x86_64.tar.gz and its .sha256, checks
# the checksum, puts its herdr-frontend folder in ~/.local/share ($XDG_DATA_HOME), adds the desktop
# entry and icon there, and links the command the same way. Anywhere else (an Intel Mac, another
# architecture or a musl Linux) it says so in one line and exits 0, installing nothing, so a
# dotfiles run on another machine doesn't fail. Safe to run again: it replaces an older app, and
# leaves the same version alone. It never installs anything else: with no herdr-core it says how to
# get one.
#
# HERDR_FRONTEND_APP_DIR (the folder that holds herdr-frontend.app, or the herdr-frontend folder on
# Linux) and HERDR_FRONTEND_BIN_DIR move the app and the command, as for `just install`.
# HERDR_FRONTEND_VERSION installs that version instead of the latest. HERDR_FRONTEND_OLD_APP_DIR
# is where older installs put herdr-frontend.app on macOS: /Applications, a scratch folder in
# tests.
# HERDR_FRONTEND_RELEASE_URL (the latest release's JSON) and HERDR_FRONTEND_DOWNLOAD_URL (where
# each release's files are, under v<version>/) point it at another server, a local one in tests.
#
# When the GitHub CLI is installed and logged in, the latest release is read from GitHub's API with
# its token (`gh auth token`), on curl's stdin, so it's in no process's arguments: GitHub allows a
# user 5000 requests an hour, and an address without a token 60. Without one it reads it
# unauthenticated. The downloads, from github.com, need no token.
#
# The app's updates (`herdr-frontend update`, and the window's own) run this same script, built
# into the binary, with HERDR_FRONTEND_UPDATE set and HERDR_FRONTEND_VERSION and
# HERDR_FRONTEND_STAGE_DIR given:
#
# - `stage` downloads and checks the version as an install does, into
#   <stage dir>/<version>/herdr-frontend.app (herdr-frontend on Linux), and leaves the installed
#   app alone;
# - `swap` checks that staged app again and swaps it in for the installed one. On macOS that's
#   the one in ~/Applications, as for an install: it also removes an older /Applications copy
#   and links the command.
#
# Neither prints the notes; the update restarts the window itself.
set -euo pipefail

repo=eli0shin/herdr-frontend
release_url=${HERDR_FRONTEND_RELEASE_URL:-https://api.github.com/repos/$repo/releases/latest}
download_url=${HERDR_FRONTEND_DOWNLOAD_URL:-https://github.com/$repo/releases/download}
bin=${HERDR_FRONTEND_BIN_DIR:-$HOME/.local/bin}
mode=${HERDR_FRONTEND_UPDATE:-install}
stage_dir=${HERDR_FRONTEND_STAGE_DIR:-}

say() { printf '%s\n' "$*"; }
fail() {
    say "herdr-frontend: $*" >&2
    exit 1
}

case $mode in
    install) ;;
    stage | swap)
        [[ -n ${HERDR_FRONTEND_VERSION:-} && -n $stage_dir ]] ||
            fail "HERDR_FRONTEND_UPDATE=$mode needs HERDR_FRONTEND_VERSION and HERDR_FRONTEND_STAGE_DIR"
        ;;
    *) fail "HERDR_FRONTEND_UPDATE is \"$mode\": stage, swap or unset" ;;
esac

# --- This machine -------------------------------------------------------------------------------

if ! os=$(uname -s 2>/dev/null) || ! arch=$(uname -m 2>/dev/null); then
    fail "needs uname, which every system ships; it isn't on PATH"
fi
platform=
machine="$os/$arch"
# A shell under Rosetta reports x86_64 on Apple silicon; hw.optional.arm64 tells the hardware.
if [[ $os == Darwin ]] &&
    [[ $arch == arm64 || $(sysctl -n hw.optional.arm64 2>/dev/null || true) == 1 ]]; then
    platform=macos
elif [[ $os == Linux && $arch == x86_64 ]]; then
    # The build links glibc; musl's ldd says it's musl.
    if [[ $(ldd --version 2>&1 || true) == *musl* ]]; then
        machine="$machine (musl)"
    else
        platform=linux
    fi
fi
if [[ -z $platform ]]; then
    # An install skips, so a dotfiles run on any machine succeeds; the app's update can't get here
    # on a machine it doesn't run on, so there it's an error.
    if [[ $mode == install ]]; then
        say "herdr-frontend: macOS on Apple silicon and Linux on x86_64 only; skipping install on $machine."
        exit 0
    fi
    fail "herdr-frontend runs on macOS on Apple silicon and Linux on x86_64 only; there's no build for $machine"
fi
if [[ $platform == macos ]]; then
    for tool in curl shasum hdiutil ditto codesign plutil; do
        command -v "$tool" >/dev/null 2>&1 || fail "needs $tool, which macOS ships; it isn't on PATH"
    done
    apps=${HERDR_FRONTEND_APP_DIR:-$HOME/Applications}
    old_apps=${HERDR_FRONTEND_OLD_APP_DIR:-/Applications}
    bundle=herdr-frontend.app
else
    for tool in curl sha256sum tar; do
        command -v "$tool" >/dev/null 2>&1 || fail "needs $tool; it isn't on PATH"
    done
    data=${XDG_DATA_HOME:-$HOME/.local/share}
    apps=${HERDR_FRONTEND_APP_DIR:-$data}
    bundle=herdr-frontend
fi

# The binary inside the app at $1.
binary_in() {
    if [[ $platform == macos ]]; then
        printf '%s\n' "$1/Contents/MacOS/herdr-frontend"
    else
        printf '%s\n' "$1/bin/herdr-frontend"
    fi
}

# A file's SHA-256.
sha256() {
    if [[ $platform == macos ]]; then
        shasum -a 256 "$1" | awk '{ print $1 }'
    else
        sha256sum "$1" | awk '{ print $1 }'
    fi
}

# Set once remove_old_app has taken an older /Applications copy away, or had to leave it.
moved_out=
left_old=
tmp=$(mktemp -d "${TMPDIR:-/tmp}/herdr-frontend-install.XXXXXX")
mount=$tmp/mount
partial=
cleanup() {
    if [[ -d $mount ]]; then hdiutil detach "$mount" -quiet -force 2>/dev/null || true; fi
    if [[ -n $partial ]]; then rm -rf "$partial"; fi
    rm -rf "$tmp"
}
trap cleanup EXIT

# --- The release -------------------------------------------------------------------------------

# The GitHub CLI's token for github.com, when it's installed and logged in: GitHub's API allows a
# user 5000 requests an hour, and an address without a token 60. Only GitHub's API gets it.
github_token() {
    [[ $release_url == https://api.github.com/* ]] || return 0
    command -v gh >/dev/null 2>&1 || return 0
    local token
    token=$(GH_PROMPT_DISABLED=1 GH_NO_UPDATE_NOTIFIER=1 gh auth token --hostname github.com 2>/dev/null) ||
        return 0
    if [[ $token =~ ^[[:graph:]]+$ ]]; then printf '%s\n' "$token"; fi
}

# Reads the latest release into $tmp/release.json, with the token when there's one. curl reads the
# header from its stdin (`-H @-`), through a pipe from printf, a builtin, so the token is in no
# process's arguments and on no disk. GitHub refusing it (curl's 22, a revoked token, say) asks
# again without one.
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

version=${HERDR_FRONTEND_VERSION:-}
if [[ -z $version ]]; then
    read_release || fail "can't read the latest release from $release_url"
    if [[ $platform == macos ]]; then
        tag=$(plutil -extract tag_name raw -o - "$tmp/release.json" 2>/dev/null) ||
            fail "the latest release at $release_url has no tag_name"
    else
        # No jq: the tag is a plain string, once in the answer.
        tag=$(tr -d '\n' <"$tmp/release.json" |
            sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p')
        [[ -n $tag ]] || fail "the latest release at $release_url has no tag_name"
    fi
    version=${tag#v}
fi
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]] || fail "\"$version\" isn't a version"

if [[ $platform == macos ]]; then
    name=herdr-frontend-$version-macos.dmg
    checked="a validly signed herdr-frontend $version"
else
    name=herdr-frontend-$version-linux-x86_64.tar.gz
    checked="herdr-frontend $version"
fi
app=$apps/$bundle
installed=$(binary_in "$app")

# Whether $1 is $checked: a validly signed herdr-frontend.app of $version on macOS, a
# herdr-frontend folder of $version with its desktop entry on Linux.
is_version() {
    local binary
    binary=$(binary_in "$1")
    [[ -x $binary ]] || return 1
    [[ $("$binary" --version 2>/dev/null || true) == "herdr-frontend $version" ]] || return 1
    if [[ $platform == macos ]]; then
        codesign --verify --deep --strict "$1" 2>/dev/null
    else
        [[ -f $1/share/applications/dev.herdr.frontend.desktop ]]
    fi
}

# Downloads the release's .dmg (tarball on Linux) and .sha256, checks the checksum, and copies the
# app inside, once its signature (on macOS) and version check out, to $1.
download() {
    say "Downloading herdr-frontend $version..."
    curl -fsSL "$download_url/v$version/$name" -o "$tmp/$name" ||
        fail "can't download $name from $download_url/v$version (a new release's build takes a few minutes; try again then)"
    curl -fsSL "$download_url/v$version/$name.sha256" -o "$tmp/$name.sha256" ||
        fail "can't download $name.sha256 from $download_url/v$version"

    # The .sha256 is `shasum -a 256`'s line: the hash, two spaces, the file name.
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
        [[ $(ls -A "$unpacked") == herdr-frontend ]] || fail "$name holds more than a herdr-frontend folder"
        is_version "$unpacked/herdr-frontend" || fail "herdr-frontend in $name isn't $checked"
        mv "$unpacked/herdr-frontend" "$1" || fail "can't move herdr-frontend out of $name"
        return
    fi
    mkdir -p "$mount"
    hdiutil attach "$tmp/$name" -readonly -nobrowse -noautoopen -mountpoint "$mount" -quiet ||
        fail "can't open $name"
    [[ -d $mount/herdr-frontend.app ]] || fail "$name has no herdr-frontend.app"
    is_version "$mount/herdr-frontend.app" ||
        fail "herdr-frontend.app in $name isn't a validly signed herdr-frontend $version"
    ditto "$mount/herdr-frontend.app" "$1" || fail "can't copy herdr-frontend.app out of $name"
    # Left mounted if it's busy; the exit's cleanup forces it.
    if hdiutil detach "$mount" -quiet 2>/dev/null; then rmdir "$mount"; fi
}

# Swaps the app at $1 in for the installed one, as `just install` does: beside the old bundle,
# then two renames, so a running window keeps its open executable until it restarts.
swap() {
    mkdir -p "$apps" || fail "can't create $apps"
    [[ -w $apps ]] || fail "can't write to $apps; set HERDR_FRONTEND_APP_DIR to a folder you can"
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
    say "Installed herdr-frontend $version at $app."
}

# Linux: the desktop entry and its icon in $XDG_DATA_HOME, so launchers list the app and tie its
# window (app id dev.herdr.frontend) to the entry. Exec names the installed binary, since a
# launcher's PATH may lack ~/.local/bin.
desktop_entry() {
    local entries=$data/applications icons=$data/icons/hicolor/scalable/apps
    local entry=$app/share/applications/dev.herdr.frontend.desktop
    mkdir -p "$entries" "$icons" || fail "can't create $entries and $icons"
    if ! awk -v exec="$installed" '/^Exec=/ { print "Exec=\"" exec "\""; next } { print }' "$entry" \
        >"$entries/dev.herdr.frontend.desktop.new" ||
        ! mv "$entries/dev.herdr.frontend.desktop.new" "$entries/dev.herdr.frontend.desktop"; then
        fail "can't write $entries/dev.herdr.frontend.desktop"
    fi
    cp "$app/share/icons/hicolor/scalable/apps/dev.herdr.frontend.svg" "$icons/" ||
        fail "can't copy the icon into $icons"
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database -q "$entries" 2>/dev/null || true
    fi
}

# macOS: removes an older install's /Applications/herdr-frontend.app, now that the app is in
# ~/Applications, where that needs no sudo. It's renamed aside first, so a removal that stops
# partway leaves no broken herdr-frontend.app behind. Where it can't go, it stays, and one line on
# stderr says so (the updates pass that line on).
remove_old_app() {
    [[ $platform == macos ]] || return 0
    local old=$old_apps/$bundle aside
    [[ -e $old ]] || return 0
    # HERDR_FRONTEND_APP_DIR=/Applications installs there: that copy is the new one.
    [[ $(cd "$old_apps" && pwd -P) != "$(cd "$apps" && pwd -P)" ]] || return 0
    aside=$old_apps/.$bundle.removing.$$
    if mv "$old" "$aside" 2>/dev/null; then
        moved_out=1
        if rm -rf "$aside" 2>/dev/null; then
            say "Removed the older copy at $old."
            return
        fi
        say "herdr-frontend: removing the older copy at $old needs sudo for some of it; what's left is at $aside (sudo rm -rf '$aside')" >&2
        return
    fi
    left_old=1
    say "herdr-frontend: left the older copy at $old in place: removing it needs sudo (sudo rm -rf '$old')" >&2
}

# Whether $version has the `herdr-frontend restart` command: 0.2.2 and later.
has_restart() {
    local major minor patch
    IFS=. read -r major minor patch <<<"${version%%-*}"
    ((major > 0 || minor > 2 || (minor == 2 && patch > 1)))
}

# Links $bin/herdr-frontend to the installed binary.
link_command() {
    mkdir -p "$bin" || fail "can't create $bin"
    if [[ -d $bin/herdr-frontend && ! -L $bin/herdr-frontend ]]; then
        fail "can't link $bin/herdr-frontend: it's a folder"
    fi
    ln -sfn "$installed" "$bin/herdr-frontend"
    say "Linked $bin/herdr-frontend."
}

case $mode in
    stage)
        # One folder per version; a stager writes beside it, then renames it into place.
        staged=$stage_dir/$version
        if is_version "$staged/$bundle"; then
            say "herdr-frontend $version is downloaded already."
        else
            mkdir -p "$stage_dir" || fail "can't create $stage_dir"
            partial=$(mktemp -d "$stage_dir/.partial.XXXXXX")
            download "$partial/$bundle"
            rm -rf "$staged"
            mv "$partial" "$staged" || fail "can't move the download into $staged"
            partial=
            say "Downloaded herdr-frontend $version to $staged."
        fi
        # Older downloads aren't needed any more; another stager's partial folder stays.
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
        # The app's one place on macOS is ~/Applications, whichever copy ran the update.
        if [[ $platform == macos ]]; then
            remove_old_app
            link_command
        fi
        exit 0
        ;;
esac

replaced=
if is_version "$app"; then
    say "herdr-frontend $version is already installed at $app."
    # A folder unpacked by hand, or an entry deleted since, gets its desktop entry back.
    if [[ $platform == linux ]]; then desktop_entry; fi
else
    download "$tmp/$bundle"
    swap "$tmp/$bundle"
    replaced=1
fi
remove_old_app

# --- The command -------------------------------------------------------------------------------

link_command
case ":$PATH:" in
    *":$bin:"*) ;;
    *)
        say ""
        say "$bin is not on PATH. Add it to your shell's profile to use the herdr-frontend command:"
        say "  export PATH=\"$bin:\$PATH\""
        ;;
esac

# --- herdr-core --------------------------------------------------------------------------------

# Where the app looks for it (crates/herdr-client/src/transport.rs `find_hc`), less the login
# shell's PATH, which this shell mostly has already.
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
    say "herdr-frontend needs herdr-core (hc), which isn't installed. Install it with:"
    say "  curl -fsSL https://releases.herdr.dev/core/install.sh | sh"
    say "herdr-frontend starts it when it opens."
fi

# A window already open keeps running the version it started with. One from the /Applications
# copy just removed can't start itself again from there: it's restarted on the new app now.
if [[ -n $moved_out || -n $replaced ]] && "$installed" status >/dev/null 2>&1; then
    say ""
    if [[ -n $moved_out ]]; then
        # 0.2.1 and older have no `restart`: they'd take it for a window's arguments and open one.
        if ! has_restart || ! "$installed" restart; then
            say "Quit and reopen herdr-frontend to run $version from $app."
        fi
    elif [[ -n $left_old ]]; then
        # An older window would start itself again from the copy left there.
        say "A herdr-frontend window is open on the version it started with: quit it and open"
        say "herdr-frontend from $app to run $version."
    else
        say "A herdr-frontend window is open on the version it started with: \`herdr-frontend update\`"
        say "restarts it on $version (or quit and reopen it)."
    fi
fi

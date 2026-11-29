#!/bin/bash
# Installs herdr-frontend from its latest GitHub release:
#
#   curl -fsSL https://raw.githubusercontent.com/eli0shin/herdr-frontend/main/install.sh | bash
#
# Downloads herdr-frontend-<version>-macos.dmg and its .sha256, checks the checksum, copies
# herdr-frontend.app out of the .dmg into /Applications and links the herdr-frontend command into
# ~/.local/bin (docs/release.md "Installing and updating"). Apple silicon Macs only: anywhere else
# (Linux, an Intel Mac) it says so in one line and exits 0, installing nothing, so a dotfiles run
# on another machine doesn't fail. Safe to run again: it replaces an older app, and leaves the same
# version alone. It never installs anything else: with no herdr-core it says how to get one.
#
# HERDR_FRONTEND_APP_DIR and HERDR_FRONTEND_BIN_DIR move the app and the command, as for
# `just install`. HERDR_FRONTEND_VERSION installs that version instead of the latest.
# HERDR_FRONTEND_RELEASE_URL (the latest release's JSON) and HERDR_FRONTEND_DOWNLOAD_URL (where
# each release's files are, under v<version>/) point it at another server, a local one in tests.
#
# The app's updates (`herdr-frontend update`, and the window's own) run this same script, built
# into the binary, with HERDR_FRONTEND_UPDATE set and HERDR_FRONTEND_VERSION and
# HERDR_FRONTEND_STAGE_DIR given:
#
# - `stage` downloads and checks the version as an install does, into
#   <stage dir>/<version>/herdr-frontend.app, and leaves the installed app alone;
# - `swap` checks that staged app again and swaps it in for the installed one.
#
# Neither links the command or prints the notes; the update restarts the window itself.
set -euo pipefail

repo=eli0shin/herdr-frontend
release_url=${HERDR_FRONTEND_RELEASE_URL:-https://api.github.com/repos/$repo/releases/latest}
download_url=${HERDR_FRONTEND_DOWNLOAD_URL:-https://github.com/$repo/releases/download}
apps=${HERDR_FRONTEND_APP_DIR:-/Applications}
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

# --- This Mac ----------------------------------------------------------------------------------

if ! os=$(uname -s 2>/dev/null) || ! arch=$(uname -m 2>/dev/null); then
    fail "needs uname, which every system ships; it isn't on PATH"
fi
# A shell under Rosetta reports x86_64 on Apple silicon; hw.optional.arm64 tells the hardware.
if [[ $os != Darwin ]] ||
    [[ $arch != arm64 && $(sysctl -n hw.optional.arm64 2>/dev/null || true) != 1 ]]; then
    # An install skips, so a dotfiles run on any machine succeeds; the app's update can't get here
    # on a machine it doesn't run on, so there it's an error.
    if [[ $mode == install ]]; then
        say "herdr-frontend: macOS on Apple silicon only; skipping install on $os/$arch."
        exit 0
    fi
    fail "herdr-frontend runs on macOS on Apple silicon only; there's no build for $os/$arch"
fi
for tool in curl shasum hdiutil ditto codesign plutil; do
    command -v "$tool" >/dev/null 2>&1 || fail "needs $tool, which macOS ships; it isn't on PATH"
done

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

version=${HERDR_FRONTEND_VERSION:-}
if [[ -z $version ]]; then
    curl -fsSL -H 'Accept: application/vnd.github+json' "$release_url" -o "$tmp/release.json" ||
        fail "can't read the latest release from $release_url"
    tag=$(plutil -extract tag_name raw -o - "$tmp/release.json" 2>/dev/null) ||
        fail "the latest release at $release_url has no tag_name"
    version=${tag#v}
fi
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]] || fail "\"$version\" isn't a version"

name=herdr-frontend-$version-macos.dmg
app=$apps/herdr-frontend.app
installed=$app/Contents/MacOS/herdr-frontend

# Whether $1 is a validly signed herdr-frontend.app of $version.
is_version() {
    [[ -x $1/Contents/MacOS/herdr-frontend ]] &&
        [[ $("$1/Contents/MacOS/herdr-frontend" --version 2>/dev/null || true) == "herdr-frontend $version" ]] &&
        codesign --verify --deep --strict "$1" 2>/dev/null
}

# Downloads the release's .dmg and .sha256, checks the checksum, and copies the app inside, once
# its signature and version check out, to $1.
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
    have=$(shasum -a 256 "$tmp/$name" | awk '{ print $1 }')
    [[ $have == "$want" ]] ||
        fail "$name doesn't match its checksum (got $have, expected $want): the download is damaged; nothing was installed"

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
    [[ -w $apps ]] || fail "can't write to $apps; set HERDR_FRONTEND_APP_DIR to a folder you can (~/Applications, say)"
    rm -rf "$app.new" "$app.old"
    mv "$1" "$app.new" || fail "can't move herdr-frontend.app into $apps"
    if [[ -e $app ]]; then mv "$app" "$app.old"; fi
    mv "$app.new" "$app"
    rm -rf "$app.old"
    codesign --verify --strict "$app" || fail "$app isn't validly signed after the move"
    /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$app" ||
        true
    say "Installed herdr-frontend $version at $app."
}

case $mode in
    stage)
        # One folder per version; a stager writes beside it, then renames it into place.
        staged=$stage_dir/$version
        if is_version "$staged/herdr-frontend.app"; then
            say "herdr-frontend $version is downloaded already."
        else
            mkdir -p "$stage_dir" || fail "can't create $stage_dir"
            partial=$(mktemp -d "$stage_dir/.partial.XXXXXX")
            download "$partial/herdr-frontend.app"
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
        staged=$stage_dir/$version/herdr-frontend.app
        is_version "$staged" || fail "$staged isn't a validly signed herdr-frontend $version; download it again"
        swap "$staged"
        rm -rf "${staged%/*}"
        exit 0
        ;;
esac

replaced=
if is_version "$app"; then
    say "herdr-frontend $version is already installed at $app."
else
    download "$tmp/herdr-frontend.app"
    swap "$tmp/herdr-frontend.app"
    replaced=1
fi

# --- The command -------------------------------------------------------------------------------

mkdir -p "$bin" || fail "can't create $bin"
if [[ -d $bin/herdr-frontend && ! -L $bin/herdr-frontend ]]; then
    fail "can't link $bin/herdr-frontend: it's a folder"
fi
ln -sfn "$installed" "$bin/herdr-frontend"
say "Linked $bin/herdr-frontend."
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

# A window already open keeps running the version it started with.
if [[ -n $replaced ]] && "$installed" status >/dev/null 2>&1; then
    say ""
    say "A herdr-frontend window is open on the version it started with: \`herdr-frontend update\`"
    say "restarts it on $version (or quit and reopen it)."
fi

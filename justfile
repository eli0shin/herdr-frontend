# herdr-frontend tasks. The toolchain comes from rust-toolchain.toml.

bin := "target/debug/herdr-frontend"

# List the recipes.
default:
    @just --list

# Build every crate.
build:
    cargo build

# Run the pin, build lock and version checks, fmt, clippy, the tests and the bindings check, as CI does.
test: check-pins
    scripts/test-build-lock
    scripts/sync-version --check
    cargo fmt --all -- --check
    cargo clippy --all-targets --locked -- -D warnings
    cargo test --locked
    cargo clippy --locked -p ghostty-vt-sys --all-targets --features bindgen -- -D warnings
    just bindings --check

# Open the app window.
run *args:
    cargo run -p herdr-frontend -- {{args}}

# Render a scene headless to target/snap/<scene>.png (`just snap --list` lists scenes).
snap scene="hello" *args: build
    #!/usr/bin/env bash
    set -euo pipefail
    if [ "{{scene}}" = "--list" ]; then exec {{bin}} --list-scenes; fi
    mkdir -p target/snap
    {{bin}} --snap target/snap/{{scene}}.png --scene {{scene}} {{args}}
    echo target/snap/{{scene}}.png

# Run the full app and Herdr app through the scenarios on isolated cores, screenshot each step
# into target/e2e/<run>/ (opens windows on your display; docs/e2e.md).
e2e *args:
    HERDR_E2E=1 cargo test -p herdr-frontend --test e2e -- {{args}}

# Time keys from input to the screen in the release app on an isolated core, stage by stage, with the
# frame pacing (opens a window on your display; docs/latency.md). `--idle <seconds>` measures the
# window's GPU cost at rest instead; `--summarize <trace>` reports a trace you recorded by hand.
latency *args:
    #!/usr/bin/env bash
    set -euo pipefail
    # Cargo runs the test from crates/app: relative paths in the arguments mean where you ran just.
    export HERDR_LATENCY_CWD="{{invocation_directory()}}"
    case " {{args}} " in
        *" --summarize "*) exec cargo test -q -p herdr-frontend --test latency -- {{args}} ;;
    esac
    cargo build --release -p herdr-frontend
    HERDR_LATENCY=1 HERDR_LATENCY_APP="$PWD/target/release/herdr-frontend" cargo test -p herdr-frontend --test latency -- {{args}}

# Compare the terminal renderer with Ghostty.app, pixel by pixel (opens a Ghostty window per screen).
ghostty-diff *screens:
    scripts/ghostty-diff {{screens}}

# Build target/release/herdr-frontend.app: the release build, icon, Info.plist and license files, signed ad hoc.
bundle:
    scripts/bundle-macos

# Build the release download into target/dist with its .sha256: herdr-frontend-<version>-macos.dmg on an Apple silicon Mac, herdr-frontend-<version>-linux-x86_64.tar.gz on Linux (docs/release.md).
package:
    {{ if os() == "linux" { "scripts/release-linux" } else { "scripts/release-macos" } }}

# Run `just package`'s Developer ID signing with a throwaway self-signed identity, into target/dist-dry-run/.
package-dry-run:
    scripts/release-signing-dry-run

# Install herdr-frontend.app to ~/Applications and the herdr-frontend command to ~/.local/bin.
install:
    scripts/install-macos

# Regenerate assets/icon/Assets.car and herdr-frontend.icns from herdr-frontend.icon (needs Xcode).
icon:
    scripts/make-icon

# Time N terminal panes all changing at once against the 120 Hz frame (renderer gate 3).
pane-budget:
    cargo run --release -p herdr-frontend --example pane-budget

# Time how soon a trackpad scroll shows and how closely the screen follows a flick, at 120 Hz.
scroll-latency:
    cargo run --release -p herdr-frontend --example scroll-latency

# Check the Rune pin against Rune's own patch list at the pinned rev.
check-pins:
    scripts/check-rune-pins

# Regenerate crates/ghostty-vt-sys/src/bindings.rs from the pinned headers (`--check` fails on a diff).
bindings *args:
    cargo run --locked -p ghostty-vt-sys --features bindgen --bin ghostty-vt-bindgen -- {{args}}

# Run what CI runs, on this Mac, so the macOS-only code and tests are checked too: prints `local-ci: PASS <sha>`.
ci:
    scripts/local-ci

# Build the iOS design build (design/ios, ticket 076) and open it in the Simulator: the iPad mini
# unless a simulator is named, such as "iPhone 17". It installs beside the real app as "herdr design".
ios-design simulator="iPad mini (A17 Pro)":
    scripts/ios-design "{{simulator}}"

# Re-render docs/design/ios.md's screenshots: taps through the design build on its own simulators.
ios-design-shots:
    scripts/ios-design-shots

# Serve the throwaway iOS/iPadOS UI prototype (ticket 073, prototypes/ios/) to this Mac and to a
# phone or iPad on the same network. `prototypes/ios/shots.sh` re-renders its screenshots.
prototype-ios port="8073":
    #!/usr/bin/env bash
    set -euo pipefail
    ip="$(ipconfig getifaddr en0 2>/dev/null || hostname -I 2>/dev/null | cut -d' ' -f1 || true)"
    echo "prototype: http://localhost:{{port}}/${ip:+  (phone or iPad: http://$ip:{{port}}/)}"
    exec python3 -m http.server {{port}} --bind 0.0.0.0 --directory prototypes/ios

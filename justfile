bin := "target/debug/horde"

# List the recipes.
default:
    @just --list

# Build every crate.
build:
    cargo build

# Run the checks and tests CI runs.
test: check-pins
    scripts/sync-version --check
    python3 scripts/rerun_unacquired_test.py
    cargo fmt --all -- --check
    cargo clippy --all-targets --locked -- -D warnings
    cargo test --locked
    cargo clippy --locked -p ghostty-vt-sys --all-targets --features bindgen -- -D warnings
    just bindings --check

# Build the tests without running them.
test-build:
    cargo test --locked --no-run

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

# Run the app through the e2e scenarios on isolated cores, screenshotting each step into target/e2e/<run>/.
e2e *args:
    HERDR_E2E=1 cargo test --workspace --test e2e -- {{args}}

# Time keys from input to the screen in the release app (`--idle <seconds>`: GPU cost at rest; `--summarize <trace>`: report a trace).
latency *args:
    #!/usr/bin/env bash
    set -euo pipefail
    export HERDR_LATENCY_CWD="{{invocation_directory()}}"
    case " {{args}} " in
        *" --summarize "*) exec cargo test -q -p herdr-frontend --test latency -- {{args}} ;;
    esac
    cargo build --release -p herdr-frontend
    HERDR_LATENCY=1 HERDR_LATENCY_APP="${CARGO_TARGET_DIR:-$PWD/target}/release/horde" cargo test -p herdr-frontend --test latency -- {{args}}

# Compare the terminal renderer with Ghostty, pixel by pixel.
ghostty-diff *screens:
    scripts/ghostty-diff {{screens}}

# Build target/release/Horde.app, signed ad hoc.
bundle:
    scripts/bundle-macos

# Build the release download and its .sha256 into target/dist.
package:
    {{ if os() == "linux" { "scripts/release-linux" } else { "scripts/release-macos" } }}

# Dry-run `just package`'s signing with a throwaway identity, into target/dist-dry-run/.
package-dry-run:
    scripts/release-signing-dry-run

# Install Horde.app to ~/Applications and the horde and herdr-frontend commands to ~/.local/bin.
install:
    scripts/install-macos

# Regenerate assets/icon/Assets.car and herdr-frontend.icns from herdr-frontend.icon (needs Xcode).
icon:
    scripts/make-icon

# Time N terminal panes all changing at once against the 120 Hz frame.
pane-budget:
    cargo run --release -p herdr-frontend --example pane-budget

# Time how soon a trackpad scroll shows and how closely the screen follows a flick, at 120 Hz.
scroll-latency:
    cargo run --release -p herdr-frontend --example scroll-latency

# Check the Rune pin against Rune's own patch list at the pinned rev.
check-pins:
    scripts/check-rune-pins

# Build ghostty-vt-sys as a tagged release does, from a clean cache (arguments go to cargo).
tagged-build *args:
    scripts/check-tagged-build {{args}}

# Regenerate the libghostty-vt bindings (`--check` fails on a diff).
bindings *args:
    cargo run --locked -p ghostty-vt-sys --features bindgen --bin ghostty-vt-bindgen -- {{args}}

# Check that the iOS app builds, as CI's macos job does.
ios-check:
    rustup target add aarch64-apple-ios aarch64-apple-ios-sim
    IPHONEOS_DEPLOYMENT_TARGET=$(scripts/bundle-ios deployment-target) cargo clippy --locked -p herdr-frontend-ios --target aarch64-apple-ios -- -D warnings
    IPHONEOS_DEPLOYMENT_TARGET=$(scripts/bundle-ios deployment-target) cargo clippy --locked -p herdr-frontend-ios --target aarch64-apple-ios-sim -- -D warnings
    scripts/bundle-ios sim >/dev/null

# Build the iOS app for the simulator and open it there.
ios-sim simulator="":
    scripts/ios-sim {{quote(simulator)}}

# Build the release iOS app and install and open it on the paired iPhones and iPads in reach.
ios-install device="":
    scripts/ios-install {{quote(device)}}

# Build the release iOS app, sign it for the App Store and upload it to TestFlight.
testflight *args:
    scripts/ios-testflight {{args}}

# Serve the throwaway iOS/iPadOS UI prototype to this Mac and phones or iPads on the network.
prototype-ios port="8073":
    #!/usr/bin/env bash
    set -euo pipefail
    ip="$(ipconfig getifaddr en0 2>/dev/null || hostname -I 2>/dev/null | cut -d' ' -f1 || true)"
    echo "prototype: http://localhost:{{port}}/${ip:+  (phone or iPad: http://$ip:{{port}}/)}"
    exec python3 -m http.server {{port}} --bind 0.0.0.0 --directory prototypes/ios

# Horde tasks (the herdr-frontend workspace). The toolchain comes from rust-toolchain.toml.

bin := "target/debug/horde"

# List the recipes.
default:
    @just --list

# Build every crate.
build:
    cargo build

# Run the pin and version checks, fmt, clippy, the tests, the bindings check and the CI scripts' tests (CI runs it on Linux and macOS).
test: check-pins
    scripts/sync-version --check
    python3 scripts/rerun_unacquired_test.py
    cargo fmt --all -- --check
    cargo clippy --all-targets --locked -- -D warnings
    cargo test --locked
    cargo clippy --locked -p ghostty-vt-sys --all-targets --features bindgen -- -D warnings
    just bindings --check

# Build `just test`'s tests without running them, which builds `just e2e`'s too (CI's macos job runs
# the scenarios beside the tests this way; docs/ci.md).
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

# Run the full app through the scenarios on isolated cores, checking each step and screenshotting it
# into target/e2e/<run>/, beside Herdr app where it's installed (opens windows on your display;
# docs/e2e.md). CI runs `just e2e --app frontend`. It builds the workspace's tests, as `just test`'s
# `cargo test` does, so it reuses that build: `-p herdr-frontend` would leave out the iOS crate's
# features (herdr-client's `ssh`) and rebuild tokio, rune and the crates on them (docs/ci.md).
e2e *args:
    HERDR_E2E=1 cargo test --workspace --test e2e -- {{args}}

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
    HERDR_LATENCY=1 HERDR_LATENCY_APP="${CARGO_TARGET_DIR:-$PWD/target}/release/horde" cargo test -p herdr-frontend --test latency -- {{args}}

# Compare the terminal renderer with Ghostty, pixel by pixel: a Ghostty window per screen on macOS, a headless Hyprland output on Linux.
ghostty-diff *screens:
    scripts/ghostty-diff {{screens}}

# Build target/release/Horde.app: the release build, icon, Info.plist and license files, signed ad hoc.
bundle:
    scripts/bundle-macos

# Build the release download into target/dist with its .sha256: horde-<version>-macos.dmg on an Apple silicon Mac, horde-<version>-linux-x86_64.tar.gz on Linux (docs/release.md).
package:
    {{ if os() == "linux" { "scripts/release-linux" } else { "scripts/release-macos" } }}

# Run `just package`'s Developer ID signing with a throwaway self-signed identity, into target/dist-dry-run/.
package-dry-run:
    scripts/release-signing-dry-run

# Install Horde.app to ~/Applications and the horde and herdr-frontend commands to ~/.local/bin.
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

# Build ghostty-vt-sys in a copy of this tree at a release tag with an empty libghostty-vt cache, as a release does (CI's tagged-build job). Arguments go to cargo, such as `--target aarch64-unknown-linux-gnu` for the Linux Zig build on a Mac.
tagged-build *args:
    scripts/check-tagged-build {{args}}

# Regenerate crates/ghostty-vt-sys/src/bindings.rs from the pinned headers (`--check` fails on a diff).
bindings *args:
    cargo run --locked -p ghostty-vt-sys --features bindgen --bin ghostty-vt-bindgen -- {{args}}

# docs/ios.md: clippy for an iPhone and the simulator, then the simulator's bundle with its icon.
# Clippy runs at scripts/bundle-ios's IPHONEOS_DEPLOYMENT_TARGET, read from it: ring's build script
# reruns when it changes, so a different value rebuilt ring, russh and the crates on them at every step.
# Check that the iOS app builds, as CI's macos job does.
ios-check:
    rustup target add aarch64-apple-ios aarch64-apple-ios-sim
    IPHONEOS_DEPLOYMENT_TARGET=$(scripts/bundle-ios deployment-target) cargo clippy --locked -p herdr-frontend-ios --target aarch64-apple-ios -- -D warnings
    IPHONEOS_DEPLOYMENT_TARGET=$(scripts/bundle-ios deployment-target) cargo clippy --locked -p herdr-frontend-ios --target aarch64-apple-ios-sim -- -D warnings
    scripts/bundle-ios sim >/dev/null

# docs/ios.md: the iPad mini simulator unless you name another (`just ios-sim "iPhone 17"`).
# Build the iOS app for the simulator and open it there.
ios-sim simulator="":
    scripts/ios-sim {{quote(simulator)}}

# docs/ios.md: signed for development under the team, Xcode making the profile; name a device for one.
# Build the release iOS app and install and open it on the paired iPhones and iPads in reach.
ios-install device="":
    scripts/ios-install {{quote(device)}}

# docs/ios.md "TestFlight": Xcode signs with the team's cloud-managed distribution certificate, as
# its account (or an App Store Connect API key) allows; `--export` signs into target/ios/testflight/.
# Build the release iOS app, sign it for the App Store and upload it to TestFlight.
testflight *args:
    scripts/ios-testflight {{args}}

# Serve the throwaway iOS/iPadOS UI prototype (ticket 073, prototypes/ios/) to this Mac and to a
# phone or iPad on the same network. `prototypes/ios/shots.sh` re-renders its screenshots.
prototype-ios port="8073":
    #!/usr/bin/env bash
    set -euo pipefail
    ip="$(ipconfig getifaddr en0 2>/dev/null || hostname -I 2>/dev/null | cut -d' ' -f1 || true)"
    echo "prototype: http://localhost:{{port}}/${ip:+  (phone or iPad: http://$ip:{{port}}/)}"
    exec python3 -m http.server {{port}} --bind 0.0.0.0 --directory prototypes/ios

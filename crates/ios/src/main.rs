#[cfg(target_os = "ios")]
mod app;
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
mod files;
#[cfg(target_os = "ios")]
mod host;
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
mod keys;
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
mod network;
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
mod settings;

#[cfg(target_os = "ios")]
fn main() {
    host::run();
}

#[cfg(not(target_os = "ios"))]
fn main() {
    eprintln!(
        "herdr-frontend-ios runs on iPhone and iPad only: `just ios-sim` or `just ios-install`"
    );
    std::process::exit(2);
}

use herdr_client::{HcCommand, Transport};
use herdr_frontend::home::Home;
use herdr_frontend::link::Live;

fn main() {
    // `ls`, `do`, `status` and `commands` talk to the running window (`docs/cli.md`).
    let args: Vec<String> = std::env::args().skip(1).collect();
    // The released version: changesets sets it in the workspace Cargo.toml (`docs/release.md`).
    if args == ["--version"] {
        println!("horde {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    // Installs the latest release over this app and restarts the window (`docs/cli.md`).
    if args.first().is_some_and(|a| a == "update") {
        std::process::exit(herdr_frontend::update::cli(&args));
    }
    // Moves the old herdr-frontend's folders and app to Horde's, once, by hand (`docs/cli.md`).
    if args.first().is_some_and(|a| a == "migrate") {
        std::process::exit(herdr_frontend::migrate::cli(&args));
    }
    // Restarts the window on the installed app, for `install.sh` (`docs/cli.md`).
    if args.first().is_some_and(|a| a == "restart") {
        std::process::exit(herdr_frontend::update::restart_cli(&args));
    }
    if herdr_frontend::control::is_subcommand(&args) {
        std::process::exit(herdr_frontend::control::client(&args));
    }
    // A bare launch while a window serves this home brings that window forward instead.
    if args.is_empty() && herdr_frontend::control::raise_running() {
        return;
    }
    // The terminals need a libghostty-vt the bindings work with; stop before opening a window.
    if let Err(mismatch) = ghostty_vt_sys::check_version() {
        eprintln!("horde: {mismatch}");
        std::process::exit(1);
    }
    // `--snap`, `--tree` and `--script` draw scenes with no core, and never touch a real one.
    if rune::is_headless() {
        herdr_frontend::app().run();
        return;
    }
    // A window opened from inside a terminal or `hc exec` must outlive it: it starts itself again
    // without the terminal's variables, before anything else runs (`herdr_frontend::detach`).
    herdr_frontend::detach::leave_terminal();
    // Before Rune's launch threads, so the Dock files the app under its own number.
    herdr_frontend::window::check_in();
    // `hc connect`, as Herdr app connects: the core `HC_SESSION` names, or the default one.
    let link = Live::new(Transport::Hc(HcCommand::found()));
    herdr_frontend::live(link, Some(Home::from_env())).run();
}

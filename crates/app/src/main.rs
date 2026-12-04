use herdr_client::{HcCommand, Transport};
use herdr_frontend::home::Home;
use herdr_frontend::link::Live;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args == ["--version"] {
        println!("horde {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if args.first().is_some_and(|a| a == "update") {
        std::process::exit(herdr_frontend::update::cli(&args));
    }
    if args.first().is_some_and(|a| a == "migrate") {
        std::process::exit(herdr_frontend::migrate::cli(&args));
    }
    if args.first().is_some_and(|a| a == "restart") {
        std::process::exit(herdr_frontend::update::restart_cli(&args));
    }
    if herdr_frontend::control::is_subcommand(&args) {
        std::process::exit(herdr_frontend::control::client(&args));
    }
    if args.is_empty() && herdr_frontend::control::raise_running() {
        return;
    }
    if let Err(mismatch) = ghostty_vt_sys::check_version() {
        eprintln!("horde: {mismatch}");
        std::process::exit(1);
    }
    if rune::is_headless() {
        herdr_frontend::app().run();
        return;
    }
    herdr_frontend::detach::leave_terminal();
    herdr_frontend::window::check_in();
    let link = Live::new(Transport::Hc(HcCommand::found()));
    herdr_frontend::live(link, Some(Home::from_env())).run();
}

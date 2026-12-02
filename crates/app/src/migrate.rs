//! `horde migrate`: moves what the app left under its old name, herdr-frontend, to Horde's
//! places, once, run by hand on each machine (`docs/cli.md` "migrate"). Neither the app nor its
//! updates ever do it on their own.
//!
//! - The config folder `${XDG_CONFIG_HOME:-~/.config}/herdr-frontend` moves to
//!   [`crate::control::config_home`]'s `horde`, unless it's a link: then it's the dotfiles', which
//!   move it themselves, and it stays where it is.
//! - The state folder `${XDG_STATE_HOME:-~/.local/state}/herdr-frontend` moves to `horde`, less
//!   the old window's dead control socket.
//! - Once Horde is installed beside it, the old app goes: `~/Applications/herdr-frontend.app`
//!   on macOS, and on Linux `~/.local/share/herdr-frontend` with its desktop entry and icon.
//!   A `herdr-frontend` command link that pointed into it then points at Horde's binary.
//!
//! Nothing is overwritten: a new folder that already holds files stops it before anything
//! moves, and so does a window of either app still open on the folders.

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::update::Layout;

/// The app's old name: its folders, its app and its command.
pub const OLD_NAME: &str = "herdr-frontend";
/// The old window's control socket, in the old state folder (and, for 0.1.1 and older, in the
/// old config folder).
pub const OLD_SOCKET: &str = "herdr-frontend.sock";
/// The old app id on Linux: the desktop entry's and the icon's file names.
pub const OLD_APP_ID: &str = "dev.herdr.frontend";

/// Where the old and the new things are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Places {
    pub old_config: PathBuf,
    pub new_config: PathBuf,
    pub old_state: PathBuf,
    pub new_state: PathBuf,
    pub layout: Layout,
    /// The old installed app: `herdr-frontend.app` on macOS, the `herdr-frontend` folder on Linux.
    pub old_app: PathBuf,
    /// The installed Horde, beside it ([`Layout::name`]).
    pub new_app: PathBuf,
    /// Linux: the old app's desktop entry and icon in `$XDG_DATA_HOME`. None on macOS.
    pub old_desktop: Vec<PathBuf>,
    /// Where the commands are linked: `$HORDE_BIN_DIR`, else `~/.local/bin`.
    pub bin: PathBuf,
}

impl Places {
    /// This machine's, from the environment, as the app and `install.sh` find them.
    pub fn from_env() -> Result<Places, String> {
        Places::from_vars(|name| std::env::var_os(name), Layout::HERE)
    }

    /// From the variables `var` gives, empty ones counting as unset, for `layout`. `$HORDE_HOME`
    /// fails: the app then uses that folder, not the ones this would move into.
    pub fn from_vars(
        var: impl Fn(&str) -> Option<OsString>,
        layout: Layout,
    ) -> Result<Places, String> {
        let var = |name: &str| var(name).filter(|v| !v.is_empty()).map(PathBuf::from);
        if let Some(home) = var(crate::control::HOME_VAR) {
            return Err(format!(
                "{} is set to {}, so Horde doesn't use the folders migrate moves into; run it \
                 without {0}",
                crate::control::HOME_VAR,
                home.display()
            ));
        }
        let home = var("HOME").ok_or("HOME isn't set")?;
        let base = |xdg: &str, fallback: &str| var(xdg).unwrap_or_else(|| home.join(fallback));
        let config = base("XDG_CONFIG_HOME", ".config");
        let state = base("XDG_STATE_HOME", ".local/state");
        let data = base("XDG_DATA_HOME", ".local/share");
        let (apps, old_app_name, old_desktop) = match layout {
            Layout::Bundle => (
                var("HORDE_APP_DIR").unwrap_or_else(|| home.join("Applications")),
                format!("{OLD_NAME}.app"),
                Vec::new(),
            ),
            Layout::Folder => (
                var("HORDE_APP_DIR").unwrap_or_else(|| data.clone()),
                OLD_NAME.to_owned(),
                vec![
                    data.join(format!("applications/{OLD_APP_ID}.desktop")),
                    data.join(format!("icons/hicolor/scalable/apps/{OLD_APP_ID}.svg")),
                ],
            ),
        };
        Ok(Places {
            old_config: config.join(OLD_NAME),
            new_config: config.join("horde"),
            old_state: state.join(OLD_NAME),
            new_state: state.join("horde"),
            layout,
            old_app: apps.join(old_app_name),
            new_app: apps.join(layout.name()),
            old_desktop,
            bin: var("HORDE_BIN_DIR").unwrap_or_else(|| home.join(".local/bin")),
        })
    }
}

/// `horde migrate`: 0 when everything that could move did (or there was nothing), 1 with the
/// reason on stderr when it refused or failed, 2 for a usage error.
pub fn cli(args: &[String]) -> i32 {
    if args != ["migrate"] {
        eprintln!("horde: usage: horde migrate");
        return 2;
    }
    let result = Places::from_env().and_then(|places| migrate(&places, &mut std::io::stdout()));
    match result {
        Ok(()) => 0,
        Err(why) => {
            eprintln!("horde: {why}");
            1
        }
    }
}

/// What's at an old folder's place.
enum Old {
    Missing,
    /// A link, to where it points: left for the dotfiles.
    Link(PathBuf),
    Folder,
}

impl Old {
    fn at(path: &Path) -> Old {
        match std::fs::symlink_metadata(path) {
            Err(_) => Old::Missing,
            Ok(meta) if meta.file_type().is_symlink() => {
                Old::Link(std::fs::read_link(path).unwrap_or_default())
            }
            Ok(_) => Old::Folder,
        }
    }
}

/// Moves what `places` names, saying each step on `out`. Every check comes first: an error
/// before anything moved means nothing did.
pub fn migrate(places: &Places, out: &mut dyn Write) -> Result<(), String> {
    for socket in [
        places.old_state.join(OLD_SOCKET),
        places.old_config.join(OLD_SOCKET),
    ] {
        if std::os::unix::net::UnixStream::connect(&socket).is_ok() {
            return Err(format!(
                "a herdr-frontend window is open (it answers on {}): quit it, then run horde \
                 migrate again",
                socket.display()
            ));
        }
    }
    let horde_socket = places.new_state.join(crate::control::SOCKET);
    if std::os::unix::net::UnixStream::connect(&horde_socket).is_ok() {
        return Err(format!(
            "a Horde window is open (it answers on {}): quit it, then run horde migrate again",
            horde_socket.display()
        ));
    }
    let config = Old::at(&places.old_config);
    let state = Old::at(&places.old_state);
    // The config folder's link is left alone; a state folder's link moves as it is.
    let config_moves = matches!(config, Old::Folder);
    let state_moves = !matches!(state, Old::Missing);
    for (moves, from, to) in [
        (config_moves, &places.old_config, &places.new_config),
        (state_moves, &places.old_state, &places.new_state),
    ] {
        if moves && !free(to) {
            return Err(format!(
                "{} already exists and isn't an empty folder, so {} can't move there; nothing \
                 was moved",
                to.display(),
                from.display()
            ));
        }
    }

    let mut say = |line: String| {
        let _ = writeln!(out, "{line}");
    };
    match config {
        Old::Missing => say(format!("No {} to move.", places.old_config.display())),
        Old::Link(target) => say(format!(
            "{} is a link to {}: left it for your dotfiles to move to {}.",
            places.old_config.display(),
            target.display(),
            places.new_config.display()
        )),
        Old::Folder => {
            move_folder(&places.old_config, &places.new_config)?;
            say(format!(
                "Moved {} to {}.",
                places.old_config.display(),
                places.new_config.display()
            ));
        }
    }
    match state {
        Old::Missing => say(format!("No {} to move.", places.old_state.display())),
        Old::Link(_) | Old::Folder => {
            move_folder(&places.old_state, &places.new_state)?;
            // Nobody answers on it (checked above): the old window's, left when it closed.
            let _ = std::fs::remove_file(places.new_state.join(OLD_SOCKET));
            say(format!(
                "Moved {} to {}.",
                places.old_state.display(),
                places.new_state.display()
            ));
        }
    }
    remove_old_app(places, &mut say)
}

/// Whether `path` can take a folder: nothing is there, or an empty folder (not a link to one).
fn free(path: &Path) -> bool {
    match std::fs::symlink_metadata(path) {
        Err(_) => true,
        Ok(meta) if meta.is_dir() => std::fs::read_dir(path).is_ok_and(|mut d| d.next().is_none()),
        Ok(_) => false,
    }
}

/// Moves the folder (or link) `from` to `to`, which [`free`] says can take it: a rename, or a
/// copy and a removal across volumes. A copy that fails is taken away again, and `from` stays.
fn move_folder(from: &Path, to: &Path) -> Result<(), String> {
    let failed =
        |e: std::io::Error| format!("can't move {} to {}: {e}", from.display(), to.display());
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent).map_err(failed)?;
    }
    // An empty folder in the way goes; `free` checked it's empty.
    if std::fs::symlink_metadata(to).is_ok() {
        std::fs::remove_dir(to).map_err(failed)?;
    }
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    if let Err(e) = copy_tree(from, to) {
        let _ = std::fs::remove_dir_all(to);
        return Err(failed(e));
    }
    remove(from).map_err(failed)
}

/// Copies `from` to `to`: folders, files and links (as links). Sockets are left out.
fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::FileTypeExt;
    let kind = std::fs::symlink_metadata(from)?.file_type();
    if kind.is_symlink() {
        std::os::unix::fs::symlink(std::fs::read_link(from)?, to)
    } else if kind.is_dir() {
        std::fs::create_dir(to)?;
        for entry in std::fs::read_dir(from)? {
            let entry = entry?;
            copy_tree(&entry.path(), &to.join(entry.file_name()))?;
        }
        Ok(())
    } else if kind.is_socket() {
        Ok(())
    } else {
        std::fs::copy(from, to).map(drop)
    }
}

/// Removes a folder with all it holds, or a file or link.
fn remove(path: &Path) -> std::io::Result<()> {
    if std::fs::symlink_metadata(path)?.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    }
}

/// Removes the old app once Horde's binary is installed beside it, renamed aside first so a
/// removal that stops partway leaves no broken app at the old name. A `herdr-frontend` command
/// link into it is pointed at Horde's binary.
fn remove_old_app(places: &Places, say: &mut dyn FnMut(String)) -> Result<(), String> {
    let old_there = std::fs::symlink_metadata(&places.old_app).is_ok();
    let leftovers: Vec<&PathBuf> = places
        .old_desktop
        .iter()
        .filter(|p| std::fs::symlink_metadata(p).is_ok())
        .collect();
    if !old_there && leftovers.is_empty() {
        say(format!("No {} to remove.", places.old_app.display()));
        return Ok(());
    }
    let new_binary = places.layout.binary(&places.new_app);
    if !new_binary.is_file() {
        say(format!(
            "Left {}: Horde isn't installed at {} yet. Install it, then run horde migrate again \
             to remove the old app.",
            places.old_app.display(),
            places.new_app.display()
        ));
        return Ok(());
    }
    let old_binary = places.layout.binary(&places.old_app);
    if old_there {
        let mut aside = places.old_app.as_os_str().to_owned();
        aside.push(format!(".removing.{}", std::process::id()));
        let aside = PathBuf::from(aside);
        std::fs::rename(&places.old_app, &aside)
            .and_then(|()| remove(&aside))
            .map_err(|e| format!("can't remove {}: {e}", places.old_app.display()))?;
        say(format!("Removed {}.", places.old_app.display()));
    }
    for file in leftovers {
        std::fs::remove_file(file).map_err(|e| format!("can't remove {}: {e}", file.display()))?;
        say(format!("Removed {}.", file.display()));
    }
    let link = places.bin.join(OLD_NAME);
    let into_old = std::fs::read_link(&link)
        .is_ok_and(|to| to == old_binary || to.starts_with(&places.old_app));
    if into_old {
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(&new_binary, &link)
            .map_err(|e| format!("can't link {}: {e}", link.display()))?;
        say(format!(
            "Linked {} to {}.",
            link.display(),
            new_binary.display()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use herdr_client::process::{unanswered, without_children};
    use std::collections::HashMap;

    /// A scratch folder under `/tmp`, where a socket's path stays short.
    fn scratch(name: &str) -> PathBuf {
        let dir = PathBuf::from(format!("/tmp/horde-migrate-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn places(dir: &Path, layout: Layout) -> Places {
        let vars = HashMap::from([("HOME", dir.as_os_str().to_owned())]);
        Places::from_vars(|name| vars.get(name).cloned(), layout).unwrap()
    }

    fn run(places: &Places) -> (Result<(), String>, String) {
        let mut out = Vec::new();
        let result = migrate(places, &mut out);
        (result, String::from_utf8(out).unwrap())
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn read(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap()
    }

    /// An installed app of `layout` at `app` whose binary says `says`.
    fn install(layout: Layout, app: &Path, says: &str) {
        write(&layout.binary(app), says);
    }

    #[test]
    fn the_places_follow_the_xdg_variables_and_the_app_dir() {
        let vars: HashMap<&str, OsString> = HashMap::from([
            ("HOME", "/h".into()),
            ("XDG_CONFIG_HOME", "/c".into()),
            ("XDG_STATE_HOME", "".into()),
            ("XDG_DATA_HOME", "/d".into()),
        ]);
        let mac = Places::from_vars(|n| vars.get(n).cloned(), Layout::Bundle).unwrap();
        assert_eq!(mac.old_config, Path::new("/c/herdr-frontend"));
        assert_eq!(mac.new_config, Path::new("/c/horde"));
        assert_eq!(mac.old_state, Path::new("/h/.local/state/herdr-frontend"));
        assert_eq!(mac.new_state, Path::new("/h/.local/state/horde"));
        assert_eq!(mac.old_app, Path::new("/h/Applications/herdr-frontend.app"));
        assert_eq!(mac.new_app, Path::new("/h/Applications/Horde.app"));
        assert!(mac.old_desktop.is_empty());
        assert_eq!(mac.bin, Path::new("/h/.local/bin"));

        let linux = Places::from_vars(|n| vars.get(n).cloned(), Layout::Folder).unwrap();
        assert_eq!(linux.old_app, Path::new("/d/herdr-frontend"));
        assert_eq!(linux.new_app, Path::new("/d/horde"));
        assert_eq!(
            linux.old_desktop,
            [
                PathBuf::from("/d/applications/dev.herdr.frontend.desktop"),
                PathBuf::from("/d/icons/hicolor/scalable/apps/dev.herdr.frontend.svg"),
            ]
        );

        let mut moved = vars.clone();
        moved.insert("HORDE_APP_DIR", "/apps".into());
        moved.insert("HORDE_BIN_DIR", "/bin2".into());
        let mac = Places::from_vars(|n| moved.get(n).cloned(), Layout::Bundle).unwrap();
        assert_eq!(mac.old_app, Path::new("/apps/herdr-frontend.app"));
        assert_eq!(mac.bin, Path::new("/bin2"));

        let mut home = vars.clone();
        home.insert("HORDE_HOME", "/one".into());
        let err = Places::from_vars(|n| home.get(n).cloned(), Layout::Bundle).unwrap_err();
        assert!(err.contains("HORDE_HOME is set to /one"), "{err}");
    }

    #[test]
    fn the_folders_move_and_the_old_app_goes_once_horde_is_installed() {
        let dir = scratch("moves");
        let p = places(&dir, Layout::Bundle);
        write(&p.old_config.join("settings.json"), "{\"zoom\": 1.1}");
        write(&p.old_config.join("frontend"), "herdr-frontend\n");
        write(&p.old_state.join("view.json"), "{}");
        write(&p.old_state.join(OLD_SOCKET), "");
        // An empty folder Horde made is no obstacle.
        std::fs::create_dir_all(&p.new_state).unwrap();
        install(Layout::Bundle, &p.old_app, "old");
        install(Layout::Bundle, &p.new_app, "new");
        std::fs::create_dir_all(&p.bin).unwrap();
        let old_binary = Layout::Bundle.binary(&p.old_app);
        std::os::unix::fs::symlink(&old_binary, p.bin.join(OLD_NAME)).unwrap();

        let (result, out) = run(&p);
        assert_eq!(result, Ok(()), "{out}");
        assert_eq!(read(&p.new_config.join("settings.json")), "{\"zoom\": 1.1}");
        assert_eq!(read(&p.new_config.join("frontend")), "herdr-frontend\n");
        assert_eq!(read(&p.new_state.join("view.json")), "{}");
        assert!(!p.new_state.join(OLD_SOCKET).exists());
        assert!(!p.old_config.exists() && !p.old_state.exists());
        assert!(!p.old_app.exists());
        assert_eq!(read(&Layout::Bundle.binary(&p.new_app)), "new");
        assert_eq!(
            std::fs::read_link(p.bin.join(OLD_NAME)).unwrap(),
            Layout::Bundle.binary(&p.new_app)
        );
        for line in [
            format!(
                "Moved {} to {}.",
                p.old_config.display(),
                p.new_config.display()
            ),
            format!(
                "Moved {} to {}.",
                p.old_state.display(),
                p.new_state.display()
            ),
            format!("Removed {}.", p.old_app.display()),
        ] {
            assert!(out.contains(&line), "{line:?} not in:\n{out}");
        }

        // Again: nothing left to move.
        let (result, out) = run(&p);
        assert_eq!(result, Ok(()));
        assert!(
            out.contains(&format!("No {} to move.", p.old_config.display())),
            "{out}"
        );
        assert!(
            out.contains(&format!("No {} to remove.", p.old_app.display())),
            "{out}"
        );
        assert_eq!(read(&p.new_config.join("settings.json")), "{\"zoom\": 1.1}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_config_folder_that_is_a_link_is_left_for_the_dotfiles() {
        let dir = scratch("link");
        let p = places(&dir, Layout::Bundle);
        let dotfiles = dir.join("dotfiles/home/.config/herdr-frontend");
        write(&dotfiles.join("settings.json"), "{}");
        std::fs::create_dir_all(p.old_config.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&dotfiles, &p.old_config).unwrap();
        // The dotfiles may have made the new one already: it isn't in the way of a link.
        write(&p.new_config.join("settings.json"), "{\"new\": true}");
        write(&p.old_state.join("view.json"), "{}");

        let (result, out) = run(&p);
        assert_eq!(result, Ok(()), "{out}");
        assert!(
            out.contains(&format!(
                "{} is a link to {}: left it for your dotfiles",
                p.old_config.display(),
                dotfiles.display()
            )),
            "{out}"
        );
        assert!(
            std::fs::symlink_metadata(&p.old_config)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(read(&dotfiles.join("settings.json")), "{}");
        assert_eq!(read(&p.new_config.join("settings.json")), "{\"new\": true}");
        assert_eq!(read(&p.new_state.join("view.json")), "{}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_folder_with_files_stops_it_before_anything_moves() {
        let dir = scratch("full");
        let p = places(&dir, Layout::Bundle);
        write(&p.old_config.join("keys.json"), "old keys");
        write(&p.old_state.join("view.json"), "old view");
        // Horde ran before the migration and wrote its state.
        write(&p.new_state.join("view.json"), "new view");
        install(Layout::Bundle, &p.old_app, "old");
        install(Layout::Bundle, &p.new_app, "new");

        let (result, out) = run(&p);
        let err = result.unwrap_err();
        assert!(
            err.contains(&format!(
                "{} already exists and isn't an empty folder",
                p.new_state.display()
            )),
            "{err}"
        );
        assert!(out.is_empty(), "{out}");
        assert_eq!(read(&p.old_config.join("keys.json")), "old keys");
        assert!(!p.new_config.exists());
        assert_eq!(read(&p.old_state.join("view.json")), "old view");
        assert_eq!(read(&p.new_state.join("view.json")), "new view");
        assert!(p.old_app.exists(), "the old app stays too");

        // A file where the config folder would go stops it too.
        std::fs::remove_dir_all(&p.new_state).unwrap();
        write(&p.new_config, "a file");
        assert!(run(&p).0.unwrap_err().contains("isn't an empty folder"));
        assert_eq!(read(&p.old_state.join("view.json")), "old view");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_open_window_of_either_app_stops_it() {
        let dir = scratch("open");
        let p = places(&dir, Layout::Bundle);
        write(&p.old_config.join("keys.json"), "{}");
        std::fs::create_dir_all(&p.old_state).unwrap();
        std::fs::create_dir_all(&p.new_state).unwrap();
        for (socket, app) in [
            (
                p.old_state.join(OLD_SOCKET),
                "a herdr-frontend window is open",
            ),
            (
                p.new_state.join(crate::control::SOCKET),
                "a Horde window is open",
            ),
        ] {
            let window =
                without_children(|| std::os::unix::net::UnixListener::bind(&socket)).unwrap();
            let err = run(&p).0.unwrap_err();
            assert!(err.starts_with(app), "{err}");
            assert!(p.old_config.join("keys.json").exists());
            drop(window);
            assert!(unanswered(&socket, std::time::Duration::from_secs(5)));
            std::fs::remove_file(&socket).unwrap();
        }
        assert_eq!(run(&p).0, Ok(()));
        assert!(p.new_config.join("keys.json").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_old_app_stays_until_horde_is_installed() {
        let dir = scratch("uninstalled");
        let p = places(&dir, Layout::Bundle);
        install(Layout::Bundle, &p.old_app, "old");

        let (result, out) = run(&p);
        assert_eq!(result, Ok(()));
        assert!(out.contains("Horde isn't installed at"), "{out}");
        assert!(p.old_app.exists());

        install(Layout::Bundle, &p.new_app, "new");
        let (result, out) = run(&p);
        assert_eq!(result, Ok(()));
        assert!(
            out.contains(&format!("Removed {}.", p.old_app.display())),
            "{out}"
        );
        assert!(!p.old_app.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn on_linux_the_old_folder_entry_and_icon_go() {
        let dir = scratch("linux");
        let p = places(&dir, Layout::Folder);
        install(Layout::Folder, &p.old_app, "old");
        install(Layout::Folder, &p.new_app, "new");
        for file in &p.old_desktop {
            write(file, "old");
        }
        // A link install.sh made elsewhere is left alone.
        std::fs::create_dir_all(&p.bin).unwrap();
        std::os::unix::fs::symlink("/elsewhere/herdr-frontend", p.bin.join(OLD_NAME)).unwrap();

        let (result, out) = run(&p);
        assert_eq!(result, Ok(()), "{out}");
        assert!(!p.old_app.exists());
        for file in &p.old_desktop {
            assert!(!file.exists(), "{} left", file.display());
        }
        assert_eq!(read(&Layout::Folder.binary(&p.new_app)), "new");
        assert_eq!(
            std::fs::read_link(p.bin.join(OLD_NAME)).unwrap(),
            Path::new("/elsewhere/herdr-frontend")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_copied_across_volumes_keeps_its_links_and_leaves_its_sockets() {
        let dir = scratch("copy");
        let from = dir.join("from");
        write(&from.join("a/b.json"), "b");
        std::os::unix::fs::symlink("/somewhere", from.join("link")).unwrap();
        let socket = from.join("s.sock");
        drop(without_children(|| std::os::unix::net::UnixListener::bind(&socket)).unwrap());
        copy_tree(&from, &dir.join("to")).unwrap();
        assert_eq!(read(&dir.join("to/a/b.json")), "b");
        assert_eq!(
            std::fs::read_link(dir.join("to/link")).unwrap(),
            Path::new("/somewhere")
        );
        assert!(std::fs::symlink_metadata(dir.join("to/s.sock")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

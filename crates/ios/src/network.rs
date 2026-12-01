//! Which changes of the device's network path matter to the core's connection
//! (`docs/ios.md` "Machines and connections"). The host hears every change from
//! Network.framework's path monitor (`host/path.rs`); most of them (a path turning expensive or
//! constrained, its DNS) leave the connection as it was.

/// A network path as the host reads it from an `nw_path_t`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Path {
    /// The path can carry traffic now (`nw_path_status_satisfied`).
    pub satisfied: bool,
    /// Its interfaces' names, most preferred first (`en0` for Wi-Fi, `pdp_ip0` for cellular,
    /// `utun…` for a VPN).
    pub interfaces: Vec<String>,
}

/// Whether going from path `before` to `now` should test the connection, or replace it if it
/// can't carry on: the network is back after none, or it goes over other interfaces now (Wi-Fi
/// to cellular, a new Wi-Fi). Not when it went away, as nothing reaches the core then and
/// its coming back is a change of its own; not for the monitor's first report, which is the
/// path the connection was made on; and not when only the path's other properties changed.
pub fn matters(before: Option<&Path>, now: &Path) -> bool {
    let Some(before) = before else {
        return false;
    };
    now.satisfied && (!before.satisfied || before.interfaces != now.interfaces)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(satisfied: bool, interfaces: &[&str]) -> Path {
        Path {
            satisfied,
            interfaces: interfaces.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    #[test]
    fn a_new_interface_or_the_network_coming_back_matters() {
        let wifi = path(true, &["en0"]);
        let cellular = path(true, &["pdp_ip0"]);
        let none = path(false, &[]);
        assert!(matters(Some(&wifi), &cellular));
        assert!(matters(Some(&cellular), &wifi));
        assert!(matters(Some(&none), &wifi));
        assert!(matters(Some(&path(false, &["en0"])), &wifi));
        // Tailscale coming up in front of Wi-Fi.
        assert!(matters(Some(&wifi), &path(true, &["utun4", "en0"])));
    }

    #[test]
    fn the_first_report_losing_the_network_or_the_same_path_doesnt() {
        let wifi = path(true, &["en0"]);
        assert!(!matters(None, &wifi));
        assert!(!matters(Some(&wifi), &path(false, &[])));
        assert!(!matters(Some(&wifi), &wifi.clone()));
        assert!(!matters(Some(&path(false, &[])), &path(false, &[])));
    }
}

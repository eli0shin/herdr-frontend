//! The machines the iOS app connects to (`docs/ios.md` "Machines"): each one's name, how SSH
//! reaches it, and its host key once the first connect pinned it. The list starts empty, and
//! lives in the app's state folder (`machines.json`), never in source.
//!
//! The app connects to one machine's core at a time. The machines that core has added show
//! through it, "relayed by" it, as on the desktop; a machine saved here is reached directly, so
//! it stays reachable while the machine relaying it sleeps.

use serde::{Deserialize, Serialize};

/// The state file.
pub const FILE: &str = "machines.json";

/// SSH's port, when the destination names none.
pub const SSH_PORT: u16 = 22;

/// One machine the app reaches directly.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Machine {
    /// What the app calls it everywhere: "MacBook", "devbox".
    pub name: String,
    pub host: String,
    #[serde(default = "ssh_port")]
    pub port: u16,
    pub user: String,
    /// The machine's SSH host key (an OpenSSH public key line), pinned by the first connect.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_key: Option<String>,
    /// What to run there in place of `hc connect` found the usual ways, set by hand in
    /// `machines.json`: an `hc` somewhere else, or an isolated core for testing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
}

fn ssh_port() -> u16 {
    SSH_PORT
}

impl Machine {
    /// `user@host`, with `:port` when it isn't 22: how the list shows where it is.
    pub fn destination(&self) -> String {
        if self.port == SSH_PORT {
            format!("{}@{}", self.user, self.host)
        } else {
            format!("{}@{}:{}", self.user, self.host, self.port)
        }
    }
}

/// The saved machines, and the one the app connected to last.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Machines {
    #[serde(default)]
    pub list: Vec<Machine>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<String>,
}

impl Machines {
    /// The saved file, or none when it's missing or unreadable.
    pub fn from_json(text: &str) -> Machines {
        serde_json::from_str(text).unwrap_or_default()
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("machines always serialize")
    }

    pub fn get(&self, name: &str) -> Option<&Machine> {
        self.list.iter().find(|m| m.name == name)
    }

    /// Adds a machine named `name` (or, left empty, after its host's first label) reached at
    /// `destination` (`user@host`, `user@host:port`). The list stays sorted by name.
    pub fn add(&mut self, name: &str, destination: &str) -> Result<&Machine, String> {
        let (user, host, port) = parse_destination(destination)?;
        let name = match name.trim() {
            "" => host.split('.').next().unwrap_or(&host).to_owned(),
            name => name.to_owned(),
        };
        if self.get(&name).is_some() {
            return Err(format!("There's already a machine called {name}."));
        }
        self.list.push(Machine {
            name: name.clone(),
            host,
            port,
            user,
            host_key: None,
            command: None,
        });
        self.list.sort_by_key(|m| m.name.to_lowercase());
        Ok(self.get(&name).expect("just added"))
    }

    /// Changes machine `old`: its name (empty keeps it) and where it is (`user@host[:port]`). A
    /// machine moved to another host or port forgets its pinned host key, which belongs to the
    /// old one; the last-connected mark follows a rename.
    pub fn edit(&mut self, old: &str, name: &str, destination: &str) -> Result<&Machine, String> {
        let (user, host, port) = parse_destination(destination)?;
        let name = match name.trim() {
            "" => old.to_owned(),
            name => name.to_owned(),
        };
        if name != old && self.get(&name).is_some() {
            return Err(format!("There's already a machine called {name}."));
        }
        let Some(m) = self.list.iter_mut().find(|m| m.name == old) else {
            return Err(format!("There's no machine called {old}."));
        };
        if m.host != host || m.port != port {
            m.host_key = None;
        }
        m.name = name.clone();
        m.user = user;
        m.host = host;
        m.port = port;
        if self.last.as_deref() == Some(old) {
            self.last = Some(name.clone());
        }
        self.list.sort_by_key(|m| m.name.to_lowercase());
        Ok(self.get(&name).expect("just edited"))
    }

    /// Forgets `name`, and that it was the last one.
    pub fn remove(&mut self, name: &str) {
        self.list.retain(|m| m.name != name);
        if self.last.as_deref() == Some(name) {
            self.last = None;
        }
    }

    /// Pins `name`'s host key, as its first connect saw it. True when that changed the list.
    pub fn pin(&mut self, name: &str, host_key: &str) -> bool {
        match self.list.iter_mut().find(|m| m.name == name) {
            Some(m) if m.host_key.as_deref() != Some(host_key) => {
                m.host_key = Some(host_key.to_owned());
                true
            }
            _ => false,
        }
    }
}

/// `user@host[:port]` as its parts. IPv6 addresses go in brackets: `eli@[fd7a::1]:22`.
pub fn parse_destination(text: &str) -> Result<(String, String, u16), String> {
    let text = text.trim();
    let Some((user, rest)) = text.rsplit_once('@') else {
        return Err("Say who to log in as: user@host.".into());
    };
    let user = user.trim();
    if user.is_empty() || user.contains(char::is_whitespace) {
        return Err("Say who to log in as: user@host.".into());
    }
    let (host, port) = if let Some(inner) = rest.strip_prefix('[') {
        let Some((host, after)) = inner.split_once(']') else {
            return Err("An IPv6 address needs its closing bracket.".into());
        };
        let port = match after.strip_prefix(':') {
            Some(port) => Some(port),
            None if after.is_empty() => None,
            None => return Err(format!("Can't read {text:?} as user@host:port.")),
        };
        (host, port)
    } else {
        match rest.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        }
    };
    let host = host.trim();
    if host.is_empty() || host.contains(char::is_whitespace) {
        return Err("Say which machine: user@host.".into());
    }
    let port = match port {
        None => SSH_PORT,
        Some(port) => port
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|p| *p > 0)
            .ok_or_else(|| format!("{port:?} isn't a port."))?,
    };
    Ok((user.to_owned(), host.to_owned(), port))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destinations_read_with_and_without_a_port() {
        assert_eq!(
            parse_destination("eli@macbook.local"),
            Ok(("eli".into(), "macbook.local".into(), 22))
        );
        assert_eq!(
            parse_destination(" can@10.0.0.7:2222 "),
            Ok(("can".into(), "10.0.0.7".into(), 2222))
        );
        assert_eq!(
            parse_destination("eli@[fd7a:115c::1]:22"),
            Ok(("eli".into(), "fd7a:115c::1".into(), 22))
        );
        assert_eq!(
            parse_destination("eli@[fd7a::1]"),
            Ok(("eli".into(), "fd7a::1".into(), 22))
        );
        for bad in [
            "macbook",
            "@macbook",
            "eli@",
            "eli@host:x",
            "eli@host:0",
            "e li@h",
        ] {
            assert!(parse_destination(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_machine_is_named_after_its_host_unless_named_and_names_are_unique() {
        let mut machines = Machines::default();
        assert_eq!(
            machines.add("", "eli@devbox.tail1234.ts.net").unwrap().name,
            "devbox"
        );
        assert_eq!(
            machines.add("MacBook", "eli@macbook.local").unwrap().name,
            "MacBook"
        );
        assert!(machines.add("devbox", "eli@other").is_err());
        // Sorted by name, whatever the case.
        let names: Vec<_> = machines.list.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["devbox", "MacBook"]);
    }

    #[test]
    fn a_machine_is_edited_whole_and_a_new_address_forgets_the_host_key() {
        let mut machines = Machines::default();
        machines.add("MacBook", "eli@macbok.local").unwrap();
        machines.add("devbox", "eli@devbox").unwrap();
        machines.pin("MacBook", "ssh-ed25519 AAAA");
        machines.last = Some("MacBook".into());
        // A typo in the host: fixed, and the old host's key goes.
        let m = machines
            .edit("MacBook", "", "eli@macbook.local:2222")
            .unwrap();
        assert_eq!(
            (m.host.as_str(), m.port, m.host_key.clone()),
            ("macbook.local", 2222, None)
        );
        // A rename keeps the address and the key, and the last mark follows.
        machines.pin("MacBook", "ssh-ed25519 BBBB");
        let m = machines
            .edit("MacBook", "Laptop", "eli@macbook.local:2222")
            .unwrap();
        assert_eq!(m.host_key.as_deref(), Some("ssh-ed25519 BBBB"));
        assert_eq!(machines.last.as_deref(), Some("Laptop"));
        assert!(machines.edit("Laptop", "devbox", "eli@x").is_err());
        assert!(machines.edit("nobody", "", "eli@x").is_err());
        assert!(machines.edit("Laptop", "", "nohost").is_err());
    }

    #[test]
    fn the_list_round_trips_and_a_bad_file_is_an_empty_list() {
        let mut machines = Machines::default();
        machines.add("MacBook", "eli@macbook.local:2200").unwrap();
        assert!(machines.pin("MacBook", "ssh-ed25519 AAAA"));
        assert!(!machines.pin("MacBook", "ssh-ed25519 AAAA"));
        machines.last = Some("MacBook".into());
        let again = Machines::from_json(&machines.to_json());
        assert_eq!(again, machines);
        assert_eq!(again.list[0].destination(), "eli@macbook.local:2200");
        assert_eq!(Machines::from_json("not json"), Machines::default());
        machines.remove("MacBook");
        assert_eq!(machines, Machines::default());
    }
}

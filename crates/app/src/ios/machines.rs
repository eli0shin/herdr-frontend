use serde::{Deserialize, Serialize};

pub const FILE: &str = "machines.json";

pub const SSH_PORT: u16 = 22;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Machine {
    pub name: String,
    pub host: String,
    #[serde(default = "ssh_port")]
    pub port: u16,
    pub user: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
}

fn ssh_port() -> u16 {
    SSH_PORT
}

impl Machine {
    pub fn destination(&self) -> String {
        if self.port == SSH_PORT {
            format!("{}@{}", self.user, self.host)
        } else {
            format!("{}@{}:{}", self.user, self.host, self.port)
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Machines {
    #[serde(default)]
    pub list: Vec<Machine>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<String>,
}

impl Machines {
    pub fn from_json(text: &str) -> Machines {
        serde_json::from_str(text).unwrap_or_default()
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("machines always serialize")
    }

    pub fn get(&self, name: &str) -> Option<&Machine> {
        self.list.iter().find(|m| m.name == name)
    }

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

    pub fn remove(&mut self, name: &str) {
        self.list.retain(|m| m.name != name);
        if self.last.as_deref() == Some(name) {
            self.last = None;
        }
    }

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
        let m = machines
            .edit("MacBook", "", "eli@macbook.local:2222")
            .unwrap();
        assert_eq!(
            (m.host.as_str(), m.port, m.host_key.clone()),
            ("macbook.local", 2222, None)
        );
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

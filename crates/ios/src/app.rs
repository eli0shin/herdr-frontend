use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use herdr_client::Transport;
use herdr_client::ssh::{Identity, Target};
use herdr_frontend::State;
use herdr_frontend::config::fonts::files;
use herdr_frontend::home::Home;
use herdr_frontend::ios::{AppKey, Device, Ios, Machine, Machines, machines};
use herdr_frontend::link::{Link, Live, Offline};
use rune::{AppSpec, Runtime};

const KEY_FILE: &str = "ssh/id_ed25519";

pub fn home() -> Home {
    let base = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("Library/Application Support/horde");
    let home = Home::split(base.join("config"), base.join("state"));
    let _ = std::fs::create_dir_all(home.config());
    let _ = std::fs::create_dir_all(home.state());
    home
}

pub fn fonts(home: &Home) -> PathBuf {
    home.config().join("fonts")
}

pub fn identity(home: &Home, device_name: &str) -> Identity {
    let path = home.state().join(KEY_FILE);
    if let Some(identity) = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| Identity::from_openssh(&text).ok())
    {
        return identity;
    }
    let identity = Identity::generate(&format!("Horde on {device_name}"))
        .expect("the system has a random source");
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = write_private(&path, &identity.to_openssh()) {
        eprintln!("herdr-frontend-ios: can't save the SSH key: {e}");
    }
    identity
}

fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(text.as_bytes())
}

fn seed_settings(home: &Home, device: Device) {
    let path = home.config().join(herdr_frontend::config::SETTINGS);
    if path.exists() {
        return;
    }
    let size = match device {
        Device::Pad => 13.0,
        Device::Phone => 12.5,
    };
    let settings = serde_json::json!({
        "font": files::SF_MONO_NAME,
        "font_size": size,
        "zoom": 1.0,
    });
    let _ = std::fs::write(
        &path,
        serde_json::to_string_pretty(&settings).unwrap_or_default(),
    );
}

pub struct Connection {
    pub machine: Machine,
    pub host_key: Arc<Mutex<Option<String>>>,
    target: Target,
}

impl Connection {
    pub fn link(&self) -> Box<dyn Link> {
        Box::new(Live::new(Transport::Ssh(self.target.clone())))
    }
}

pub struct Boot {
    pub home: Home,
    pub identity: Identity,
    pub device: Device,
}

impl Boot {
    pub fn new(device: Device, device_name: &str) -> Boot {
        let home = home();
        seed_settings(&home, device);
        herdr_frontend::ios::fix_default_keys(home.config());
        files::add_folder(fonts(&home));
        let identity = identity(&home, device_name);
        Boot {
            home,
            identity,
            device,
        }
    }

    pub fn state(
        &self,
        machine: Option<Machine>,
        ios: Option<Ios>,
    ) -> (AppSpec<State>, State, Option<Connection>) {
        let machines = match &ios {
            Some(ios) => ios.machines.clone(),
            None => Machines::from_json(&self.home.read(machines::FILE).unwrap_or_default()),
        };
        let machine = machine.or_else(|| {
            machines
                .last
                .as_deref()
                .and_then(|name| machines.get(name))
                .cloned()
        });
        let connection = machine.map(|machine| {
            let mut target = Target::new(
                machine.host.clone(),
                machine.port,
                machine.user.clone(),
                self.identity.clone(),
            );
            *target.host_key.lock().unwrap() = machine.host_key.clone();
            if let Some(command) = &machine.command {
                target.command = command.clone();
            }
            Connection {
                host_key: target.host_key.clone(),
                machine,
                target,
            }
        });
        let link = connection
            .as_ref()
            .map_or_else(|| Box::new(Offline) as Box<dyn Link>, Connection::link);
        let (spec, mut state) = herdr_frontend::embedded(link, Some(self.home.clone()));
        let mut ios = ios.unwrap_or_else(|| {
            Ios::new(
                self.device,
                machines.clone(),
                AppKey {
                    public: self.identity.public_line(),
                    authorize: self.identity.authorize_command(),
                },
            )
        });
        ios.connected = connection.as_ref().map(|c| c.machine.name.clone());
        state.set_ios(ios);
        (spec, state, connection)
    }
}

pub fn started(rt: &mut Runtime<State>) {
    herdr_frontend::embedded_runtime(rt);
}

use std::sync::Arc;

mod connection;
mod error;
mod machines;
mod net;
mod pending;
pub mod process;
#[cfg(all(feature = "ssh", unix))]
pub mod ssh;
mod stream;
mod supervisor;
#[cfg(all(test, unix))]
mod test_core;
mod transport;

pub use connection::{CALL_TIMEOUT, ConnectOptions, Connection, EVENTS_EXTRA_CREDIT, NEEDS, USES};
pub use error::{Error, StartupError};
pub use machines::{MachineStatus, MachineUpdate, MachineWatcher, Machines, POLL_EVERY};
pub use pending::Pending;
pub use stream::{AttachStream, EventItem, EventStream, StreamControl, StreamItem};
pub use supervisor::{
    Backoff, PROBE_TIMEOUT, Supervisor, SupervisorHandle, SupervisorOptions, Update,
};
#[cfg(unix)]
pub use transport::socket_path;
pub use transport::{HcCommand, Transport, find_hc, hc_version, usual_dirs};

pub type Wake = Arc<dyn Fn() + Send + Sync>;

pub fn no_wake() -> Wake {
    Arc::new(|| {})
}

pub mod adoption;
pub mod attention;
pub mod closed;
pub mod document;
pub mod intent;
pub mod labels;
pub mod mirror;
pub mod tree;

pub use adoption::Orphan;
pub use attention::{Agent, Alert, Attention, Displayed, Raise};
pub use document::{
    Axis, Content, DOCUMENT, Document, Extra, Kind, Node, Shows, Size, Space, Tab, Undecodable,
    fresh_id, fresh_id_on, local, machine_of, qualify,
};
pub use intent::{Adopt, Intent, Placement};
pub use labels::{SeenTracker, SeenWrite};
pub use mirror::{EditError, Layout, Mirror, Report, Round};
pub use tree::{Closed, Side, Slot};

//! The device's network path, from Network.framework's path monitor (`nw_path_monitor_t`, the
//! C API under `NWPathMonitor`): a change that matters to the core's connection
//! ([`crate::network::matters`]) has it tested, or replaced at once, rather than left to
//! keepalives that take up to a minute to give up (`docs/ios.md` "Machines and connections").

use std::cell::RefCell;
use std::ffi::{CStr, c_char, c_int, c_void};
use std::rc::Rc;

use block2::RcBlock;
// The enumeration block's `bool`, which is Objective-C's `BOOL` on Apple's arm64.
use objc2::runtime::Bool;

use crate::network::{self, Path};

/// `nw_path_status_satisfied`.
const SATISFIED: c_int = 1;

#[link(name = "Network", kind = "framework")]
unsafe extern "C" {
    fn nw_path_monitor_create() -> *mut c_void;
    fn nw_path_monitor_set_queue(monitor: *mut c_void, queue: *const c_void);
    fn nw_path_monitor_set_update_handler(
        monitor: *mut c_void,
        handler: &block2::DynBlock<dyn Fn(*mut c_void)>,
    );
    fn nw_path_monitor_start(monitor: *mut c_void);
    fn nw_path_get_status(path: *mut c_void) -> c_int;
    fn nw_path_enumerate_interfaces(
        path: *mut c_void,
        block: &block2::DynBlock<dyn Fn(*mut c_void) -> Bool>,
    );
    fn nw_interface_get_name(interface: *mut c_void) -> *const c_char;
    fn nw_path_uses_interface_type(path: *mut c_void, kind: c_int) -> bool;
    fn nw_path_is_expensive(path: *mut c_void) -> bool;
}

/// `nw_interface_type_t`'s Wi-Fi, cellular and wired, for the trace.
const KINDS: [(c_int, &str); 3] = [(1, "wifi"), (2, "cellular"), (3, "wired")];

thread_local! {
    /// The path as last reported: main thread only, where the monitor reports.
    static LAST: RefCell<Option<Path>> = const { RefCell::new(None) };
}

/// Starts the monitor for the app's lifetime, reporting on the main queue.
pub(crate) fn watch() {
    // SAFETY: the monitor is created, given the main queue and a handler, and started, as
    // Network.framework documents; it's never cancelled or released, so it lives as long as the
    // app. The handler block is copied by the monitor.
    unsafe {
        let monitor = nw_path_monitor_create();
        if monitor.is_null() {
            return;
        }
        let main = std::ptr::from_ref(dispatch2::DispatchQueue::main()).cast::<c_void>();
        nw_path_monitor_set_queue(monitor, main);
        let handler = RcBlock::new(|path: *mut c_void| changed(read(path), describe(path)));
        nw_path_monitor_set_update_handler(monitor, &handler);
        nw_path_monitor_start(monitor);
    }
}

/// What the host needs of `path`: whether it's usable, and its interfaces.
fn read(path: *mut c_void) -> Path {
    if path.is_null() {
        return Path::default();
    }
    let interfaces = Rc::new(RefCell::new(Vec::new()));
    let names = interfaces.clone();
    let each = RcBlock::new(move |interface: *mut c_void| {
        // SAFETY: `interface` is valid for the block's call; its name is a C string it owns.
        let name = unsafe { nw_interface_get_name(interface) };
        if !name.is_null() {
            // SAFETY: a non-null name is a NUL-terminated C string.
            let name = unsafe { CStr::from_ptr(name) };
            names.borrow_mut().push(name.to_string_lossy().into_owned());
        }
        // Go on to the next one.
        Bool::YES
    });
    // SAFETY: `path` is valid for the update handler's call, which this runs within; the
    // enumeration calls the block synchronously.
    let satisfied = unsafe {
        nw_path_enumerate_interfaces(path, &each);
        nw_path_get_status(path) == SATISFIED
    };
    drop(each);
    Path {
        satisfied,
        interfaces: interfaces.take(),
    }
}

/// The interface types `path` uses and whether it's expensive, for `HORDE_IOS_TRACE`;
/// empty with tracing off.
fn describe(path: *mut c_void) -> String {
    if path.is_null() || !super::trace::on() {
        return String::new();
    }
    // SAFETY: `path` is valid for the update handler's call, which this runs within.
    let (uses, expensive): (Vec<&str>, bool) = unsafe {
        (
            KINDS
                .iter()
                .filter(|(kind, _)| nw_path_uses_interface_type(path, *kind))
                .map(|(_, name)| *name)
                .collect(),
            nw_path_is_expensive(path),
        )
    };
    format!("uses [{}], expensive {expensive}", uses.join(", "))
}

/// The monitor reported `now`: the host hears about a change that matters.
fn changed(now: Path, described: String) {
    let before = LAST.with(|last| last.replace(Some(now.clone())));
    let matters = network::matters(before.as_ref(), &now);
    super::with_host(|host| host.path_reported(&now, &described, matters));
    if matters {
        super::with_host(|host| host.network_changed(&now));
    }
}

use std::cell::RefCell;
use std::ffi::{CStr, c_char, c_int, c_void};
use std::rc::Rc;

use block2::RcBlock;
use objc2::runtime::Bool;

use crate::network::{self, Path};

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

const KINDS: [(c_int, &str); 3] = [(1, "wifi"), (2, "cellular"), (3, "wired")];

thread_local! {
    static LAST: RefCell<Option<Path>> = const { RefCell::new(None) };
}

pub(crate) fn watch() {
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

fn read(path: *mut c_void) -> Path {
    if path.is_null() {
        return Path::default();
    }
    let interfaces = Rc::new(RefCell::new(Vec::new()));
    let names = interfaces.clone();
    let each = RcBlock::new(move |interface: *mut c_void| {
        let name = unsafe { nw_interface_get_name(interface) };
        if !name.is_null() {
            let name = unsafe { CStr::from_ptr(name) };
            names.borrow_mut().push(name.to_string_lossy().into_owned());
        }
        Bool::YES
    });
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

fn describe(path: *mut c_void) -> String {
    if path.is_null() || !super::trace::on() {
        return String::new();
    }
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

fn changed(now: Path, described: String) {
    let before = LAST.with(|last| last.replace(Some(now.clone())));
    let matters = network::matters(before.as_ref(), &now);
    super::with_host(|host| host.path_reported(&now, &described, matters));
    if matters {
        super::with_host(|host| host.network_changed(&now));
    }
}

//! The window: Eli's Ghostty frame (`window-decoration = false`, `feature-inventory.md` §1) and
//! where it was last time.
//!
//! The window is borderless: AppKit draws no frame, no title bar and no traffic lights (not
//! parked off the window's edge, as Herdr app does: there are none), and a borderless window's
//! corners are square. It stays resizable. It has no shadow ([`mac`]): Ghostty keeps one, but
//! WindowServer renders it again for every frame the window presents, and the working spinners
//! presented 30 to 40 a second before they turned in layers of their own (`crate::spinners`).
//! Without the shadow there is no rim either, so the terminals' background runs up to
//! SketchyBar with no line between them. The tab strip and the sidebar's top row drag it
//! (`.window_drag()`), and only they do. A double click there does nothing ([`no_zoom`]).
//!
//! A tiling window manager (AeroSpace) places and sizes it. AeroSpace floats a window with no
//! full-screen button, as a borderless one is, so it tiles this one only with an
//! `on-window-detected` rule for `dev.herdr.frontend` (README "With AeroSpace"). Its size and
//! position are saved in
//! `window.json` when it closes and when the app quits, not while it runs: in a run they are
//! the tiler's, down to the corner AeroSpace parks the windows of a hidden workspace in. It opens
//! there again, unless that place is mostly off every connected display (a display that's gone,
//! or that parking spot); then it opens centered on the main display. It never reopens zoomed
//! or full screen.
//!
//! On Linux the window keeps no place ([`KEEPS_PLACE`]): Wayland gives a client no position and
//! takes none, and Hyprland tiles the window and sizes it (`docs/research/linux.md`).

use std::cell::RefCell;
use std::rc::Rc;

use rune::{Chrome, Display, MacWindowOptions, WindowHandle, WindowOptions};
use serde::{Deserialize, Serialize};

use crate::home::{Home, WINDOW};

/// Whether the window saves its place in `window.json` and opens there again: on macOS. On
/// Linux the compositor places it, and a Wayland client can neither read nor set its position.
pub const KEEPS_PLACE: bool = cfg!(target_os = "macos");

/// The frame: borderless and resizable.
pub fn options(saved: Option<&Placement>) -> WindowOptions {
    let mut options = WindowOptions {
        borderless: true,
        resizable: true,
        ..WindowOptions::default()
    };
    if let Some(saved) = saved {
        options.position = Some(saved.position);
        options.physical_size = Some(saved.size);
    }
    options
}

/// No shadow. WindowServer renders a window's shadow again in an offscreen pass for every frame
/// the window presents, about 8 ms of GPU at 5K. With the spinners turning, the shadow took the GPU
/// from 10% to 45% busy (`docs/latency.md` "At rest").
///
/// The shadow also brings the rim: WindowServer draws a 1 pt light line (#353535 on a #1e1e1e
/// window) just inside the window's edge, with a darker pixel row under it. Tiled under
/// SketchyBar, the rim was a line between the bar and the tab strip (ticket 063). Without the
/// shadow, it's gone.
pub fn mac() -> MacWindowOptions {
    MacWindowOptions::default().shadow(false)
}

/// No titlebar band and no traffic lights; only `.window_drag()` regions move the window.
pub const CHROME: Chrome = Chrome {
    full_size_content: false,
    traffic_lights: None,
    drag_regions: true,
};

/// Where the window was, in the units Rune opens a window with. A file from an older version
/// also has `maximized`, `full_screen` and `display`, which are ignored.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    /// The frame's top-left (`WindowOptions::position`).
    pub position: (i32, i32),
    /// The content's size in physical pixels (`WindowOptions::physical_size`), which for a
    /// borderless window is the frame's.
    pub size: (u32, u32),
}

impl Placement {
    pub fn from_json(text: &str) -> Option<Placement> {
        serde_json::from_str(text)
            .ok()
            .filter(|p: &Placement| p.size.0 > 0 && p.size.1 > 0)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("a placement always serializes")
    }

    /// Whether at least half of the window is on one of `displays`. Not when the display it
    /// was on is gone, nor in the corner AeroSpace parks a hidden workspace's windows in, where
    /// a pixel of the window is left on the display.
    pub fn on(&self, displays: &[Display]) -> bool {
        let area = |w: i64, h: i64| w.max(0) * h.max(0);
        let (x, y) = (i64::from(self.position.0), i64::from(self.position.1));
        let (w, h) = (i64::from(self.size.0), i64::from(self.size.1));
        displays.iter().any(|d| {
            let (dx, dy) = (i64::from(d.position.0), i64::from(d.position.1));
            let (dw, dh) = (i64::from(d.size.0), i64::from(d.size.1));
            let shown = area(
                (x + w).min(dx + dw) - x.max(dx),
                (y + h).min(dy + dh) - y.max(dy),
            );
            2 * shown >= area(w, h)
        })
    }
}

/// Makes a double click on the drag rows do nothing, as Ghostty's borderless window has no
/// title bar to double-click. Rune carries out that double click as System Settings' "Double-click
/// a window's title bar to" says (`AppleActionOnDoubleClick`); unset, it zooms the window to the
/// display's visible frame, which takes no account of a tiling window manager's layout or bar.
/// This sets the app's default in memory only (`NSUserDefaults` `registerDefaults:`), so a
/// value set in System Settings still wins and nothing is written to disk.
#[cfg(target_os = "macos")]
pub fn no_zoom() {
    use objc2::runtime::AnyObject;
    use objc2_foundation::{NSDictionary, NSString, NSUserDefaults};

    let key = NSString::from_str("AppleActionOnDoubleClick");
    let none = NSString::from_str("None");
    let defaults = NSDictionary::<NSString, AnyObject>::from_slices(&[&*key], &[none.as_ref()]);
    // SAFETY: the dictionary's keys and values are strings, which property lists hold.
    unsafe { NSUserDefaults::standardUserDefaults().registerDefaults(&defaults) };
}

/// Elsewhere Rune maximizes on a double click, and the compositor decides: Omarchy suppresses
/// every window's maximize request.
#[cfg(not(target_os = "macos"))]
pub fn no_zoom() {}

/// Checks the app in with Launch Services on the main thread, before Rune starts the window, so
/// the Dock can reach it for its menu.
///
/// As it launches, Rune makes a symbol image on a thread of its own (`rune-launch-symbols`)
/// while `NSApplication.shared` checks the app in on the main thread. That image registers the app
/// with the Dock as its client, under the process serial number `GetCurrentProcess` gives, and
/// before the check-in is done there is none: the Dock filed the app's port under `{0, 0}`. A
/// right click on the app's Dock icon then found no port for the app, and the menu said
/// "Application Not Responding" without asking it. Checked in first, the thread registers the
/// app's own number. `NSApplication.shared` checks in through the same `GetCurrentProcess`, once
/// per process, so it only happens earlier.
#[cfg(target_os = "macos")]
pub fn check_in() {
    let _ = current_process();
}

/// Nothing to check in with elsewhere.
#[cfg(not(target_os = "macos"))]
pub fn check_in() {}

/// This process's serial number (`ProcessSerialNumber`, high and low words), checking it in with
/// Launch Services if it isn't yet; `None` when Launch Services has none for it.
#[cfg(target_os = "macos")]
fn current_process() -> Option<(u32, u32)> {
    #[repr(C)]
    struct ProcessSerialNumber {
        high: u32,
        low: u32,
    }
    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn GetCurrentProcess(psn: *mut ProcessSerialNumber) -> i16;
    }
    let mut psn = ProcessSerialNumber { high: 0, low: 0 };
    // SAFETY: HIServices fills the struct it's handed, which has `ProcessSerialNumber`'s layout.
    let err = unsafe { GetCurrentProcess(&mut psn) };
    (err == 0 && (psn.high, psn.low) != (0, 0)).then_some((psn.high, psn.low))
}

/// The open window, once Rune made it, and where to save its place.
#[derive(Clone, Default)]
pub struct Keeper {
    handle: Rc<RefCell<Option<WindowHandle>>>,
    home: Option<Home>,
}

impl Keeper {
    pub fn new(home: Option<Home>) -> Keeper {
        Keeper {
            handle: Rc::default(),
            home,
        }
    }

    /// The saved placement, if there is a readable one and the window keeps its place
    /// ([`KEEPS_PLACE`]).
    pub fn saved(&self) -> Option<Placement> {
        if !KEEPS_PLACE {
            return None;
        }
        Placement::from_json(&self.home.as_ref()?.read(WINDOW)?)
    }

    /// The window was made (`App::on_window`). A saved place that's mostly off every display
    /// moves to the middle of the main display.
    pub fn created(&self, handle: &WindowHandle, saved: Option<&Placement>) {
        *self.handle.borrow_mut() = Some(handle.clone());
        if saved.is_some_and(|p| !p.on(&rune::displays())) {
            handle.center();
        }
    }

    /// Brings the window forward and activates the app, restoring it if minimized (a bare
    /// launch while it runs, `control::raise_running`). On Wayland it asks for attention, and
    /// the compositor decides.
    pub fn raise(&self) {
        if let Some(handle) = self.handle.borrow().as_ref() {
            handle.focus();
        }
    }

    /// The open window, once Rune made it.
    pub fn handle(&self) -> Option<WindowHandle> {
        self.handle.borrow().clone()
    }

    /// The window's macOS CGWindowID (`screencapture -l`), once it's open.
    pub fn window_number(&self) -> Option<u32> {
        self.handle.borrow().as_ref()?.window_number()
    }

    /// Saves where the window is, at once: it's closing, or the app is quitting.
    ///
    /// Only then: `WindowHandle::placement` asks winit whether the window is maximized, and for
    /// a borderless window winit finds out by giving it a title bar and taking it away again,
    /// which rebuilds AppKit's title bar views each time (half the UI thread's time while
    /// AeroSpace resized the window, when this ran on every size change).
    pub fn save(&self) {
        if !KEEPS_PLACE {
            return;
        }
        let (Some(home), Some(handle)) = (&self.home, self.handle.borrow().clone()) else {
            return;
        };
        let Some(placement) = handle.placement() else {
            return;
        };
        if placement.minimized || placement.full_screen || placement.content_size.0 == 0 {
            return;
        }
        let saved = Placement {
            position: placement.position,
            size: placement.content_size,
        };
        home.save_now(WINDOW, saved.to_json());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn display(position: (i32, i32), size: (u32, u32)) -> Display {
        Display {
            id: None,
            name: None,
            position,
            size,
            scale: 2.0,
            primary: true,
        }
    }

    #[test]
    fn a_placement_reads_back_and_opens_the_window_there() {
        let p = Placement {
            position: (100, 50),
            size: (2400, 1600),
        };
        assert_eq!(Placement::from_json(&p.to_json()), Some(p.clone()));
        assert_eq!(Placement::from_json("{}"), None);
        assert_eq!(
            Placement::from_json(r#"{"position":[0,0],"size":[0,0]}"#),
            None
        );
        let options = options(Some(&p));
        assert!(options.borderless && options.resizable);
        assert_eq!(options.position, Some((100, 50)));
        assert_eq!(options.physical_size, Some((2400, 1600)));
    }

    #[test]
    fn an_older_file_reopens_neither_zoomed_nor_full_screen() {
        let old = r#"{"position": [0, 0], "size": [5120, 2880], "maximized": true,
            "full_screen": true, "display": [[0, 0], [5120, 2880]]}"#;
        assert_eq!(
            Placement::from_json(old),
            Some(Placement {
                position: (0, 0),
                size: (5120, 2880)
            })
        );
        assert!(
            !Placement::from_json(old)
                .unwrap()
                .to_json()
                .contains("maximized")
        );
    }

    /// The shadow stays off: with it would come back its GPU cost and its rim, the line
    /// where the window meets SketchyBar ([`mac`]).
    #[test]
    fn the_window_has_no_shadow_and_so_no_rim() {
        let mac = format!("{:?}", mac());
        assert!(mac.contains("shadow: Some(false)"), "{mac}");
    }

    /// What Rune reads for the double click: the app's default, unless System Settings set one.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_double_click_on_the_drag_rows_does_nothing_unless_system_settings_say_otherwise() {
        use objc2_foundation::{NSString, NSUserDefaults};

        let key = NSString::from_str("AppleActionOnDoubleClick");
        let defaults = NSUserDefaults::standardUserDefaults();
        let global = defaults
            .persistentDomainForName(&NSString::from_str("NSGlobalDomain"))
            .and_then(|d| d.objectForKey(&key))
            .and_then(|v| v.downcast::<NSString>().ok())
            .map(|v| v.to_string());
        no_zoom();
        let action = defaults.stringForKey(&key).map(|v| v.to_string());
        assert_eq!(action, Some(global.unwrap_or_else(|| "None".into())));
    }

    /// What `check_in` relies on: once the process has checked in, a thread of its own asking for
    /// it (as Rune's launch thread does when it registers with the Dock) gets the same number as
    /// the main thread. The race itself, against `NSApplication.shared`, needs a launched app and
    /// the Dock: it was checked by hand, right-clicking a release build's Dock icon.
    #[cfg(target_os = "macos")]
    #[test]
    fn once_checked_in_every_thread_gets_the_apps_own_process_number() {
        check_in();
        let main = current_process().expect("checked in, the process has a number");
        let thread = std::thread::spawn(current_process).join().unwrap();
        assert_eq!(thread, Some(main));
    }

    #[test]
    fn the_window_keeps_its_place_on_macos_only() {
        let dir = std::env::temp_dir().join(format!("hf-window-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let home = Home::at(&dir);
        let p = Placement {
            position: (100, 50),
            size: (2400, 1600),
        };
        home.save_now(WINDOW, p.to_json());
        let saved = Keeper::new(Some(home)).saved();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(saved, KEEPS_PLACE.then_some(p));
        assert_eq!(KEEPS_PLACE, cfg!(target_os = "macos"));
    }

    #[test]
    fn a_place_mostly_off_every_display_is_not_reopened() {
        // Eli's 5K display, and a smaller one to its right.
        let both = [
            display((0, 0), (5120, 2880)),
            display((5120, 0), (1280, 800)),
        ];
        let five_k = &both[..1];
        let tiled = Placement {
            position: (0, 64),
            size: (5120, 2816),
        };
        assert!(tiled.on(five_k));
        // Eli's window.json after AeroSpace hid its workspace: one pixel row and column left.
        let parked = Placement {
            position: (-5078, 2878),
            size: (5080, 2816),
        };
        assert!(!parked.on(&both));
        // The display it was on is gone.
        let on_side = Placement {
            position: (5200, 40),
            size: (1000, 600),
        };
        assert!(on_side.on(&both));
        assert!(!on_side.on(five_k));
        // Dragged half off an edge still reopens there.
        let half = Placement {
            position: (4120, 0),
            size: (2000, 1000),
        };
        assert!(half.on(five_k));
    }
}

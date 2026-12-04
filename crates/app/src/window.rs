use std::cell::RefCell;
use std::rc::Rc;

use rune::{Chrome, Display, MacWindowOptions, WindowHandle, WindowOptions};
use serde::{Deserialize, Serialize};

use crate::home::{Home, WINDOW};

pub const KEEPS_PLACE: bool = cfg!(target_os = "macos");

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

pub fn mac() -> MacWindowOptions {
    MacWindowOptions::default().shadow(false)
}

pub const CHROME: Chrome = Chrome {
    full_size_content: false,
    traffic_lights: None,
    drag_regions: true,
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    pub position: (i32, i32),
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

#[cfg(target_os = "macos")]
pub fn no_zoom() {
    use objc2::runtime::AnyObject;
    use objc2_foundation::{NSDictionary, NSString, NSUserDefaults};

    let key = NSString::from_str("AppleActionOnDoubleClick");
    let none = NSString::from_str("None");
    let defaults = NSDictionary::<NSString, AnyObject>::from_slices(&[&*key], &[none.as_ref()]);
    unsafe { NSUserDefaults::standardUserDefaults().registerDefaults(&defaults) };
}

#[cfg(not(target_os = "macos"))]
pub fn no_zoom() {}

#[cfg(target_os = "macos")]
pub fn check_in() {
    let _ = current_process();
}

#[cfg(not(target_os = "macos"))]
pub fn check_in() {}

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
    let err = unsafe { GetCurrentProcess(&mut psn) };
    (err == 0 && (psn.high, psn.low) != (0, 0)).then_some((psn.high, psn.low))
}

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

    pub fn saved(&self) -> Option<Placement> {
        if !KEEPS_PLACE {
            return None;
        }
        Placement::from_json(&self.home.as_ref()?.read(WINDOW)?)
    }

    pub fn created(&self, handle: &WindowHandle, saved: Option<&Placement>) {
        *self.handle.borrow_mut() = Some(handle.clone());
        if saved.is_some_and(|p| !p.on(&rune::displays())) {
            handle.center();
        }
    }

    pub fn raise(&self) {
        if let Some(handle) = self.handle.borrow().as_ref() {
            handle.focus();
        }
    }

    pub fn handle(&self) -> Option<WindowHandle> {
        self.handle.borrow().clone()
    }

    pub fn window_number(&self) -> Option<u32> {
        self.handle.borrow().as_ref()?.window_number()
    }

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

    #[test]
    fn the_window_has_no_shadow_and_so_no_rim() {
        let mac = format!("{:?}", mac());
        assert!(mac.contains("shadow: Some(false)"), "{mac}");
    }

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
        let parked = Placement {
            position: (-5078, 2878),
            size: (5080, 2816),
        };
        assert!(!parked.on(&both));
        let on_side = Placement {
            position: (5200, 40),
            size: (1000, 600),
        };
        assert!(on_side.on(&both));
        assert!(!on_side.on(five_k));
        let half = Placement {
            position: (4120, 0),
            size: (2000, 1000),
        };
        assert!(half.on(five_k));
    }
}

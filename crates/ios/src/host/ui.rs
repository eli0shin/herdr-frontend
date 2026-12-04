//! The UIKit pieces the app asks for: the clipboard (`UIPasteboard`, as Rune has no clipboard
//! on iOS), opening links (`UIApplication`, as Rune has no opener there) and picking font files
//! in Files (`UIDocumentPickerViewController`).

use std::cell::RefCell;
use std::path::PathBuf;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSArray, NSDictionary, NSObject, NSObjectProtocol, NSString, NSURL};
use objc2_ui_kit::{
    UIApplication, UIApplicationOpenExternalURLOptionsKey, UIDocumentPickerDelegate,
    UIDocumentPickerViewController, UIPasteboard, UIView,
};

use herdr_frontend::config::fonts::files;

/// Puts `text` on the clipboard.
pub fn copy(text: &str) {
    let board = UIPasteboard::generalPasteboard();
    // SAFETY: a string for the general pasteboard, on the main thread.
    unsafe { board.setString(Some(&NSString::from_str(text))) };
}

/// The clipboard's text, if it holds some.
pub fn pasted() -> Option<String> {
    let board = UIPasteboard::generalPasteboard();
    // SAFETY: reads the general pasteboard's string on the main thread.
    unsafe { board.string() }.map(|s| s.to_string())
}

/// Opens `url` on this device, in Safari or the app that claims it (`Tx::open_url`'s links: Rune
/// checked them, and leaves them to the host off its own windows).
pub fn open_url(mtm: MainThreadMarker, url: &str) {
    let Some(url) = NSURL::URLWithString(&NSString::from_str(url)) else {
        eprintln!("horde: can't open {url}: not a URL");
        return;
    };
    let options = NSDictionary::<UIApplicationOpenExternalURLOptionsKey, AnyObject>::new();
    // SAFETY: no options, of the dictionary type the method takes, on the main thread.
    unsafe {
        UIApplication::sharedApplication(mtm)
            .openURL_options_completionHandler(&url, &options, None);
    }
}

thread_local! {
    /// The open picker's delegate: UIKit holds a delegate weakly.
    static PICKER: RefCell<Option<Retained<FontPicker>>> = const { RefCell::new(None) };
}

/// Where the picked files go.
pub struct PickerIvars {
    folder: PathBuf,
}

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements, and `FontPicker` has no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "HerdrFontPicker"]
    #[ivars = PickerIvars]
    struct FontPicker;

    // SAFETY: `NSObjectProtocol` has no safety requirements.
    unsafe impl NSObjectProtocol for FontPicker {}

    // SAFETY: each method has the selector's signature.
    unsafe impl UIDocumentPickerDelegate for FontPicker {
        #[unsafe(method(documentPicker:didPickDocumentsAtURLs:))]
        fn picked(&self, _picker: &UIDocumentPickerViewController, urls: &NSArray<NSURL>) {
            let folder = self.ivars().folder.clone();
            let mut family = None;
            for url in urls.iter() {
                let Some(path) = url.to_file_path() else {
                    continue;
                };
                if let Some(copied) = import(&path, &folder) {
                    family = family.or_else(|| files::family_of(&copied));
                }
            }
            if let Some(family) = family {
                super::with_host(|host| host.fonts_imported(family));
            }
            super::settings::refresh();
            PICKER.with(|p| p.borrow_mut().take());
        }

        #[unsafe(method(documentPickerWasCancelled:))]
        fn cancelled(&self, _picker: &UIDocumentPickerViewController) {
            PICKER.with(|p| p.borrow_mut().take());
        }
    }
);

/// Copies the font file at `from` into `folder`, keeping its name; the copy's path.
fn import(from: &std::path::Path, folder: &std::path::Path) -> Option<PathBuf> {
    if !files::is_font_file(from) {
        return None;
    }
    std::fs::create_dir_all(folder).ok()?;
    let to = folder.join(from.file_name()?);
    match std::fs::copy(from, &to) {
        Ok(_) => Some(to),
        Err(e) => {
            eprintln!("herdr-frontend-ios: can't import {}: {e}", from.display());
            None
        }
    }
}

/// Opens Files to pick font files; they're copied into `folder`, and the first one's family
/// becomes the terminal font.
pub fn pick_fonts(view: &UIView, folder: PathBuf) {
    if let Some(controller) = view.window().and_then(|w| w.rootViewController()) {
        pick_fonts_over(&controller, folder);
    }
}

/// [`pick_fonts`], presented over `controller` (the settings, while they're open).
pub fn pick_fonts_over(controller: &objc2_ui_kit::UIViewController, folder: PathBuf) {
    let mtm = controller.mtm();
    let types = NSArray::from_retained_slice(&[NSString::from_str("public.font")]);
    // SAFETY: `initWithDocumentTypes:inMode:` with UTIs, in import mode (0): Files hands over a
    // copy of each file.
    let picker: Retained<UIDocumentPickerViewController> = unsafe {
        msg_send![UIDocumentPickerViewController::alloc(mtm), initWithDocumentTypes: &*types, inMode: 0usize]
    };
    picker.setAllowsMultipleSelection(true);
    let delegate = FontPicker::alloc(mtm).set_ivars(PickerIvars { folder });
    // SAFETY: `NSObject`'s `init`.
    let delegate: Retained<FontPicker> = unsafe { msg_send![super(delegate), init] };
    picker.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    PICKER.with(|p| *p.borrow_mut() = Some(delegate));
    controller.presentViewController_animated_completion(&picker, false, None);
}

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

pub fn copy(text: &str) {
    let board = UIPasteboard::generalPasteboard();
    unsafe { board.setString(Some(&NSString::from_str(text))) };
}

pub fn pasted() -> Option<String> {
    let board = UIPasteboard::generalPasteboard();
    unsafe { board.string() }.map(|s| s.to_string())
}

pub fn open_url(mtm: MainThreadMarker, url: &str) {
    let Some(url) = NSURL::URLWithString(&NSString::from_str(url)) else {
        eprintln!("horde: can't open {url}: not a URL");
        return;
    };
    let options = NSDictionary::<UIApplicationOpenExternalURLOptionsKey, AnyObject>::new();
    unsafe {
        UIApplication::sharedApplication(mtm)
            .openURL_options_completionHandler(&url, &options, None);
    }
}

thread_local! {
    static PICKER: RefCell<Option<Retained<FontPicker>>> = const { RefCell::new(None) };
}

pub struct PickerIvars {
    folder: PathBuf,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "HerdrFontPicker"]
    #[ivars = PickerIvars]
    struct FontPicker;

    unsafe impl NSObjectProtocol for FontPicker {}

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

pub fn pick_fonts(view: &UIView, folder: PathBuf) {
    if let Some(controller) = view.window().and_then(|w| w.rootViewController()) {
        pick_fonts_over(&controller, folder);
    }
}

pub fn pick_fonts_over(controller: &objc2_ui_kit::UIViewController, folder: PathBuf) {
    let mtm = controller.mtm();
    let types = NSArray::from_retained_slice(&[NSString::from_str("public.font")]);
    let picker: Retained<UIDocumentPickerViewController> = unsafe {
        msg_send![UIDocumentPickerViewController::alloc(mtm), initWithDocumentTypes: &*types, inMode: 0usize]
    };
    picker.setAllowsMultipleSelection(true);
    let delegate = FontPicker::alloc(mtm).set_ivars(PickerIvars { folder });
    let delegate: Retained<FontPicker> = unsafe { msg_send![super(delegate), init] };
    picker.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    PICKER.with(|p| *p.borrow_mut() = Some(delegate));
    controller.presentViewController_animated_completion(&picker, false, None);
}

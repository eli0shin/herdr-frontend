//! The key bar's share (`docs/send-files.md` "On iOS"): a menu of Photos or Files, then that
//! picker, and what's picked sent to the terminal's machine as a paste's items are
//! ([`super::send`]). Everything is presented with no animation, as the app's own screens are.

use std::cell::RefCell;

use block2::RcBlock;
use dispatch2::MainThreadBound;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSArray, NSItemProvider, NSObject, NSObjectProtocol, NSString, NSURL};
use objc2_photos_ui::{
    PHPickerConfiguration, PHPickerConfigurationAssetRepresentationMode,
    PHPickerConfigurationSelection, PHPickerFilter, PHPickerResult,
};
use objc2_ui_kit::{
    UIAlertAction, UIAlertActionStyle, UIAlertController, UIAlertControllerStyle,
    UIDocumentPickerDelegate, UIDocumentPickerViewController, UIView, UIViewController,
};

thread_local! {
    /// The open picker's delegate: UIKit holds a delegate weakly.
    static DELEGATE: RefCell<Option<Retained<NSObject>>> = const { RefCell::new(None) };
}

/// Where what's picked goes: a terminal, in the host's era at the tap.
#[derive(Clone)]
pub struct Target {
    pub address: String,
    pub era: u64,
}

/// Opens the menu over `view`, from the share key at `from` (its frame in the view, for the
/// iPad's popover): Photos, Files, or Cancel.
pub fn choose(view: &UIView, from: Option<[f32; 4]>, target: Target) {
    let Some(root) = view.window().and_then(|w| w.rootViewController()) else {
        return;
    };
    let mtm = view.mtm();
    let menu = UIAlertController::alertControllerWithTitle_message_preferredStyle(
        None,
        None,
        UIAlertControllerStyle::ActionSheet,
        mtm,
    );
    let option = |title: &str, pick: fn(&UIViewController, Target)| {
        let root = MainThreadBound::new(root.clone(), mtm);
        let target = target.clone();
        // The picker goes up once the menu has gone: UIKit runs the handler while the menu
        // is still leaving, and refuses a second presentation then.
        let handler = RcBlock::new(move |_| {
            let (root, target) = (root.get(mtm).clone(), target.clone());
            let root = MainThreadBound::new(root, mtm);
            dispatch2::DispatchQueue::main().exec_async(move || {
                let mtm = MainThreadMarker::new().expect("on the main queue");
                pick(root.get(mtm), target);
            });
        });
        UIAlertAction::actionWithTitle_style_handler(
            Some(&NSString::from_str(title)),
            UIAlertActionStyle::Default,
            Some(&handler),
            mtm,
        )
    };
    menu.addAction(&option("Photos", pick_photos));
    menu.addAction(&option("Files", pick_files));
    menu.addAction(&UIAlertAction::actionWithTitle_style_handler(
        Some(&NSString::from_str("Cancel")),
        UIAlertActionStyle::Cancel,
        None,
        mtm,
    ));
    // On iPad the sheet is a popover, which must point at something: the share key.
    if let Some(popover) = menu.popoverPresentationController() {
        popover.setSourceView(Some(view));
        if let Some([x, y, w, h]) = from {
            popover.setSourceRect(CGRect::new(
                CGPoint::new(x as f64, y as f64),
                CGSize::new(w as f64, h as f64),
            ));
        }
    }
    root.presentViewController_animated_completion(&menu, false, None);
}

/// Photos' picker (`PHPickerViewController`): images, as many as the person picks, as JPEG
/// where they're HEIC (its compatible representation). It runs out of the app's process, so
/// the app needs no access to the library.
fn pick_photos(root: &UIViewController, target: Target) {
    let mtm = root.mtm();
    // SAFETY: a fresh configuration, set up before the picker copies it.
    let config = unsafe {
        let config = PHPickerConfiguration::new();
        config.setSelectionLimit(0);
        // Numbered as they're picked, and handed over in that order: the default promises none.
        config.setSelection(PHPickerConfigurationSelection::Ordered);
        config.setFilter(Some(&PHPickerFilter::imagesFilter()));
        config.setPreferredAssetRepresentationMode(
            PHPickerConfigurationAssetRepresentationMode::Compatible,
        );
        config
    };
    // `PHPickerViewController` is a `UIViewController` on iOS, which objc2-photos-ui binds only
    // for macOS: it's made by name, from PhotosUI (linked by that crate).
    let Some(class) = AnyClass::get(c"PHPickerViewController") else {
        eprintln!("herdr-frontend-ios: no PHPickerViewController");
        return;
    };
    // SAFETY: `initWithConfiguration:` is PHPickerViewController's initializer, and the result
    // is a `UIViewController`.
    let picker: Retained<UIViewController> = unsafe {
        let picker: Allocated<UIViewController> = msg_send![class, alloc];
        msg_send![picker, initWithConfiguration: &*config]
    };
    let delegate = PhotoPicker::alloc(mtm).set_ivars(target);
    // SAFETY: `NSObject`'s `init`.
    let delegate: Retained<PhotoPicker> = unsafe { msg_send![super(delegate), init] };
    // SAFETY: the delegate answers `picker:didFinishPicking:`, the protocol's one method.
    let _: () = unsafe { msg_send![&picker, setDelegate: &*delegate] };
    DELEGATE.with(|d| *d.borrow_mut() = Some(delegate.into_super()));
    root.presentViewController_animated_completion(&picker, false, None);
}

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements, and `PhotoPicker` has no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "HerdrPhotoPicker"]
    #[ivars = Target]
    struct PhotoPicker;

    // SAFETY: `NSObjectProtocol` has no safety requirements.
    unsafe impl NSObjectProtocol for PhotoPicker {}

    impl PhotoPicker {
        /// `PHPickerViewControllerDelegate`'s `picker:didFinishPicking:`: called on a cancel
        /// too, with nothing picked.
        #[unsafe(method(picker:didFinishPicking:))]
        fn finished(&self, picker: &UIViewController, results: &NSArray<PHPickerResult>) {
            picker.dismissViewControllerAnimated_completion(false, None);
            // SAFETY: each result's item provider, read on the main thread.
            let providers: Vec<Retained<NSItemProvider>> =
                results.iter().map(|r| unsafe { r.itemProvider() }).collect();
            let target = self.ivars().clone();
            super::send::load(target.address, target.era, providers);
            DELEGATE.with(|d| d.borrow_mut().take());
        }
    }
);

/// Files' picker: any files, as many as the person picks, copied into the app (import mode)
/// and sent under their own names.
fn pick_files(root: &UIViewController, target: Target) {
    let mtm = root.mtm();
    let types = NSArray::from_retained_slice(&[NSString::from_str("public.data")]);
    // SAFETY: `initWithDocumentTypes:inMode:` with UTIs, in import mode (0): Files hands over a
    // copy of each file.
    let picker: Retained<UIDocumentPickerViewController> = unsafe {
        msg_send![UIDocumentPickerViewController::alloc(mtm), initWithDocumentTypes: &*types, inMode: 0usize]
    };
    picker.setAllowsMultipleSelection(true);
    let delegate = FilePicker::alloc(mtm).set_ivars(target);
    // SAFETY: `NSObject`'s `init`.
    let delegate: Retained<FilePicker> = unsafe { msg_send![super(delegate), init] };
    picker.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    DELEGATE.with(|d| *d.borrow_mut() = Some(delegate.into_super()));
    root.presentViewController_animated_completion(&picker, false, None);
}

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements, and `FilePicker` has no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "HerdrFilePicker"]
    #[ivars = Target]
    struct FilePicker;

    // SAFETY: `NSObjectProtocol` has no safety requirements.
    unsafe impl NSObjectProtocol for FilePicker {}

    // SAFETY: each method has the selector's signature.
    unsafe impl UIDocumentPickerDelegate for FilePicker {
        #[unsafe(method(documentPicker:didPickDocumentsAtURLs:))]
        fn picked(&self, _picker: &UIDocumentPickerViewController, urls: &NSArray<NSURL>) {
            let paths = urls.iter().filter_map(|url| url.to_file_path()).collect();
            let target = self.ivars().clone();
            super::send::send_paths(target.address, target.era, paths);
            DELEGATE.with(|d| d.borrow_mut().take());
        }

        #[unsafe(method(documentPickerWasCancelled:))]
        fn cancelled(&self, _picker: &UIDocumentPickerViewController) {
            DELEGATE.with(|d| d.borrow_mut().take());
        }
    }
);

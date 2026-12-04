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
    static DELEGATE: RefCell<Option<Retained<NSObject>>> = const { RefCell::new(None) };
}

#[derive(Clone)]
pub struct Target {
    pub address: String,
    pub era: u64,
}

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

fn pick_photos(root: &UIViewController, target: Target) {
    let mtm = root.mtm();
    let config = unsafe {
        let config = PHPickerConfiguration::new();
        config.setSelectionLimit(0);
        config.setSelection(PHPickerConfigurationSelection::Ordered);
        config.setFilter(Some(&PHPickerFilter::imagesFilter()));
        config.setPreferredAssetRepresentationMode(
            PHPickerConfigurationAssetRepresentationMode::Compatible,
        );
        config
    };
    let Some(class) = AnyClass::get(c"PHPickerViewController") else {
        eprintln!("herdr-frontend-ios: no PHPickerViewController");
        return;
    };
    let picker: Retained<UIViewController> = unsafe {
        let picker: Allocated<UIViewController> = msg_send![class, alloc];
        msg_send![picker, initWithConfiguration: &*config]
    };
    let delegate = PhotoPicker::alloc(mtm).set_ivars(target);
    let delegate: Retained<PhotoPicker> = unsafe { msg_send![super(delegate), init] };
    let _: () = unsafe { msg_send![&picker, setDelegate: &*delegate] };
    DELEGATE.with(|d| *d.borrow_mut() = Some(delegate.into_super()));
    root.presentViewController_animated_completion(&picker, false, None);
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "HerdrPhotoPicker"]
    #[ivars = Target]
    struct PhotoPicker;

    unsafe impl NSObjectProtocol for PhotoPicker {}

    impl PhotoPicker {
        #[unsafe(method(picker:didFinishPicking:))]
        fn finished(&self, picker: &UIViewController, results: &NSArray<PHPickerResult>) {
            picker.dismissViewControllerAnimated_completion(false, None);
            let providers: Vec<Retained<NSItemProvider>> =
                results.iter().map(|r| unsafe { r.itemProvider() }).collect();
            let target = self.ivars().clone();
            super::send::load(target.address, target.era, providers);
            DELEGATE.with(|d| d.borrow_mut().take());
        }
    }
);

fn pick_files(root: &UIViewController, target: Target) {
    let mtm = root.mtm();
    let types = NSArray::from_retained_slice(&[NSString::from_str("public.data")]);
    let picker: Retained<UIDocumentPickerViewController> = unsafe {
        msg_send![UIDocumentPickerViewController::alloc(mtm), initWithDocumentTypes: &*types, inMode: 0usize]
    };
    picker.setAllowsMultipleSelection(true);
    let delegate = FilePicker::alloc(mtm).set_ivars(target);
    let delegate: Retained<FilePicker> = unsafe { msg_send![super(delegate), init] };
    picker.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    DELEGATE.with(|d| *d.borrow_mut() = Some(delegate.into_super()));
    root.presentViewController_animated_completion(&picker, false, None);
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "HerdrFilePicker"]
    #[ivars = Target]
    struct FilePicker;

    unsafe impl NSObjectProtocol for FilePicker {}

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

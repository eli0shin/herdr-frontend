//! The native settings (`docs/ios.md` "Settings"): a grouped list in UIKit's own look, dark,
//! floating in the middle of the screen on iPad and full screen on iPhone. Pages push inside it:
//! Font (the families to pick from, and Add from Files…), Machines (connect, edit, delete, add)
//! and a machine's form.
//!
//! One table controller draws every page from the sections `crate::settings` builds from the
//! app's state (`State::ios_settings`); what a row does is an `Act` the host carries out on the
//! state. Every open page rebuilds after a change ([`refresh`]).

use std::cell::RefCell;

use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_foundation::{NSIndexPath, NSInteger, NSObjectProtocol, NSString};
use objc2_ui_kit::{
    NSIndexPathUIKitAdditions, UIAlertAction, UIAlertActionStyle, UIAlertController,
    UIAlertControllerStyle, UIColor, UIControlEvents, UIImage, UIModalPresentationStyle,
    UINavigationController, UIResponder, UIScrollViewDelegate, UIStepper, UITableView,
    UITableViewCell, UITableViewCellAccessoryType, UITableViewCellEditingStyle,
    UITableViewCellStyle, UITableViewController, UITableViewDataSource, UITableViewDelegate,
    UITableViewStyle, UITextField, UITextFieldViewMode, UIUserInterfaceStyle, UIViewController,
};

use crate::settings::{
    Accessory, Act, Dot, Kind, Page, Row, SIZE_MAX, SIZE_MIN, SIZE_STEP, Section, destination,
    sections,
};

thread_local! {
    /// The open pages, to rebuild after a change.
    static OPEN: RefCell<Vec<Weak<Page_>>> = const { RefCell::new(Vec::new()) };
}

pub struct PageIvars {
    page: RefCell<Page>,
    sections: RefCell<Vec<Section>>,
    /// A form's text fields, in order.
    fields: RefCell<Vec<Retained<UITextField>>>,
}

define_class!(
    // SAFETY: `UITableViewController` has no subclassing requirements, and `Page_` has no `Drop`.
    #[unsafe(super(UITableViewController, UIViewController, UIResponder, objc2_foundation::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "HerdrSettingsPage"]
    #[ivars = PageIvars]
    pub struct Page_;

    impl Page_ {
        #[unsafe(method(done:))]
        fn done(&self, _sender: Option<&AnyObject>) {
            self.dismissViewControllerAnimated_completion(true, None);
        }

        #[unsafe(method(cancel:))]
        fn cancel(&self, _sender: Option<&AnyObject>) {
            self.pop();
        }

        /// The form's Add or Save.
        #[unsafe(method(save:))]
        fn save(&self, _sender: Option<&AnyObject>) {
            let fields: Vec<String> = self
                .ivars()
                .fields
                .borrow()
                .iter()
                .map(|f| f.text().map(|t| t.to_string()).unwrap_or_default())
                .collect();
            let (name, destination) = destination(&fields);
            let old = match &*self.ivars().page.borrow() {
                Page::Form(m) => m.as_ref().map(|m| m.name.clone()),
                _ => None,
            };
            let result = super::with_host(|host| host.save_machine(old.as_deref(), &name, &destination))
                .unwrap_or_else(|| Err("The app is busy; try again.".into()));
            match result {
                Ok(()) => {
                    refresh();
                    self.pop();
                }
                Err(why) => self.alert("Can't save the machine", &why),
            }
        }

        #[unsafe(method(stepped:))]
        fn stepped(&self, stepper: &UIStepper) {
            let size = stepper.value() as f32;
            super::with_host(|host| host.font_size(size));
            refresh();
        }

        #[unsafe(method(viewWillAppear:))]
        fn view_will_appear(&self, animated: bool) {
            // SAFETY: `UIViewController`'s `viewWillAppear:` has this signature.
            let _: () = unsafe { msg_send![super(self), viewWillAppear: animated] };
            self.rebuild();
        }
    }

    // SAFETY: `NSObjectProtocol` has no safety requirements.
    unsafe impl NSObjectProtocol for Page_ {}

    // SAFETY: each method has the selector's signature.
    unsafe impl UITableViewDataSource for Page_ {
        #[unsafe(method(numberOfSectionsInTableView:))]
        fn sections_count(&self, _table: &UITableView) -> NSInteger {
            self.ivars().sections.borrow().len() as NSInteger
        }

        #[unsafe(method(tableView:numberOfRowsInSection:))]
        fn rows_count(&self, _table: &UITableView, section: NSInteger) -> NSInteger {
            self.ivars()
                .sections
                .borrow()
                .get(section as usize)
                .map_or(0, |s| s.rows.len() as NSInteger)
        }

        #[unsafe(method_id(tableView:cellForRowAtIndexPath:))]
        fn cell(&self, _table: &UITableView, at: &NSIndexPath) -> Retained<UITableViewCell> {
            let row = self.row(at);
            self.make_cell(row.as_ref(), at)
        }

        #[unsafe(method_id(tableView:titleForHeaderInSection:))]
        fn header(&self, _table: &UITableView, section: NSInteger) -> Option<Retained<NSString>> {
            let sections = self.ivars().sections.borrow();
            sections
                .get(section as usize)
                .and_then(|s| s.header.as_deref())
                .map(NSString::from_str)
        }

        #[unsafe(method_id(tableView:titleForFooterInSection:))]
        fn footer(&self, _table: &UITableView, section: NSInteger) -> Option<Retained<NSString>> {
            let sections = self.ivars().sections.borrow();
            sections
                .get(section as usize)
                .and_then(|s| s.footer.as_deref())
                .map(NSString::from_str)
        }

        #[unsafe(method(tableView:canEditRowAtIndexPath:))]
        fn can_edit(&self, _table: &UITableView, at: &NSIndexPath) -> bool {
            self.row(at).is_some_and(|r| r.delete.is_some())
        }

        #[unsafe(method(tableView:commitEditingStyle:forRowAtIndexPath:))]
        fn commit(&self, _table: &UITableView, style: UITableViewCellEditingStyle, at: &NSIndexPath) {
            if style == UITableViewCellEditingStyle::Delete
                && let Some(act) = self.row(at).and_then(|r| r.delete)
            {
                self.perform(act);
            }
        }
    }

    // SAFETY: no methods.
    unsafe impl UIScrollViewDelegate for Page_ {}

    // SAFETY: each method has the selector's signature.
    unsafe impl UITableViewDelegate for Page_ {
        #[unsafe(method(tableView:didSelectRowAtIndexPath:))]
        fn selected(&self, table: &UITableView, at: &NSIndexPath) {
            table.deselectRowAtIndexPath_animated(at, true);
            if let Some(act) = self.row(at).and_then(|r| r.select) {
                self.perform(act);
            }
        }

        #[unsafe(method(tableView:accessoryButtonTappedForRowWithIndexPath:))]
        fn info(&self, _table: &UITableView, at: &NSIndexPath) {
            if let Some(act) = self.row(at).and_then(|r| r.info) {
                self.perform(act);
            }
        }
    }
);

impl Page_ {
    pub fn new(mtm: MainThreadMarker, page: Page) -> Retained<Page_> {
        let title = match &page {
            Page::Settings => "Settings",
            Page::Font => "Font",
            Page::Machines => "Machines",
            Page::Form(None) => "Add Machine",
            Page::Form(Some(_)) => "Edit Machine",
        };
        let form = matches!(page, Page::Form(_));
        let adding = matches!(page, Page::Form(None));
        let settings = matches!(page, Page::Settings);
        let this = Page_::alloc(mtm).set_ivars(PageIvars {
            page: RefCell::new(page),
            sections: RefCell::new(Vec::new()),
            fields: RefCell::new(Vec::new()),
        });
        // SAFETY: `UITableViewController`'s `initWithStyle:`, inset grouped.
        let this: Retained<Page_> =
            unsafe { msg_send![super(this), initWithStyle: UITableViewStyle::InsetGrouped] };
        let item = this.navigationItem();
        item.setTitle(Some(&NSString::from_str(title)));
        let button = |title: &str, action, done: bool| -> Retained<objc2_ui_kit::UIBarButtonItem> {
            // SAFETY: a bar button with a title, its target this page and its action one of
            // this class's methods taking the sender.
            unsafe {
                msg_send![
                    objc2_ui_kit::UIBarButtonItem::alloc(mtm),
                    initWithTitle: &*NSString::from_str(title),
                    style: if done { 2isize } else { 0isize },
                    target: &*this,
                    action: action
                ]
            }
        };
        if settings {
            item.setRightBarButtonItem(Some(&button("Done", sel!(done:), true)));
        }
        if form {
            item.setRightBarButtonItem(Some(&button(
                if adding { "Add" } else { "Save" },
                sel!(save:),
                true,
            )));
            if adding {
                item.setLeftBarButtonItem(Some(&button("Cancel", sel!(cancel:), false)));
            }
        }
        OPEN.with(|open| {
            let mut open = open.borrow_mut();
            open.retain(|w| w.load().is_some());
            open.push(Weak::from_retained(&this));
        });
        this.rebuild();
        this
    }

    /// Back to the page before (a form's Cancel, Save, Delete).
    fn pop(&self) {
        if let Some(nav) = self.navigationController() {
            nav.popViewControllerAnimated(true);
        }
    }

    fn row(&self, at: &NSIndexPath) -> Option<Row> {
        let sections = self.ivars().sections.borrow();
        sections
            .get(at.section() as usize)?
            .rows
            .get(at.row() as usize)
            .cloned()
    }

    /// Builds the page from the state again and redraws it. A form keeps what's typed.
    fn rebuild(&self) {
        // A form builds once, and keeps what's typed.
        let form = matches!(*self.ivars().page.borrow(), Page::Form(_));
        if form && !self.ivars().sections.borrow().is_empty() {
            return;
        }
        let Some(settings) = super::with_host(|host| host.settings()).flatten() else {
            return;
        };
        let sections = sections(&self.ivars().page.borrow(), &settings);
        *self.ivars().sections.borrow_mut() = sections;
        if let Some(table) = self.tableView() {
            table.reloadData();
        }
    }

    // The cell's own labels and image view: what a plain settings row needs, and simpler than
    // content configurations for these few styles.
    #[allow(deprecated)]
    fn make_cell(&self, row: Option<&Row>, at: &NSIndexPath) -> Retained<UITableViewCell> {
        let mtm = self.mtm();
        let style = match row.map(|r| &r.kind) {
            Some(Kind::Value(_)) => UITableViewCellStyle::Value1,
            Some(Kind::Subtitle(_)) => UITableViewCellStyle::Subtitle,
            _ => UITableViewCellStyle::Default,
        };
        let cell = UITableViewCell::initWithStyle_reuseIdentifier(
            UITableViewCell::alloc(mtm),
            style,
            None,
        );
        let Some(row) = row else {
            return cell;
        };
        let label = cell.textLabel();
        if let Some(label) = &label {
            label.setText(Some(&NSString::from_str(&row.title)));
            if row.destructive {
                // SAFETY: a system color for the label, on the main thread.
                unsafe { label.setTextColor(Some(&UIColor::systemRedColor())) };
            } else if row.action {
                // SAFETY: as above.
                unsafe { label.setTextColor(Some(&UIColor::systemBlueColor())) };
            }
        }
        match &row.kind {
            Kind::Value(v) | Kind::Subtitle(v) => {
                if let Some(detail) = cell.detailTextLabel() {
                    detail.setText(Some(&NSString::from_str(v)));
                }
            }
            Kind::Field { placeholder, text } => {
                let field = self.field(at, placeholder, text);
                cell.contentView().addSubview(&field);
                let bounds = cell.contentView().bounds();
                let inset = 110.0;
                field.setFrame(objc2_core_foundation::CGRect::new(
                    objc2_core_foundation::CGPoint::new(inset, 0.0),
                    objc2_core_foundation::CGSize::new(
                        bounds.size.width - inset - 16.0,
                        bounds.size.height,
                    ),
                ));
                field.setAutoresizingMask(
                    objc2_ui_kit::UIViewAutoresizing::FlexibleWidth
                        | objc2_ui_kit::UIViewAutoresizing::FlexibleHeight,
                );
                cell.setSelectionStyle(objc2_ui_kit::UITableViewCellSelectionStyle::None);
            }
            Kind::Plain => {}
        }
        match &row.accessory {
            Accessory::None => {}
            Accessory::Disclosure => {
                cell.setAccessoryType(UITableViewCellAccessoryType::DisclosureIndicator)
            }
            Accessory::Check => cell.setAccessoryType(UITableViewCellAccessoryType::Checkmark),
            Accessory::Info => cell.setAccessoryType(UITableViewCellAccessoryType::DetailButton),
            Accessory::Stepper { value } => {
                let stepper = UIStepper::new(mtm);
                stepper.setMinimumValue(SIZE_MIN);
                stepper.setMaximumValue(SIZE_MAX);
                stepper.setStepValue(SIZE_STEP);
                stepper.setValue(*value);
                // SAFETY: `stepped:` is this class's method taking the stepper.
                unsafe {
                    stepper.addTarget_action_forControlEvents(
                        Some(self.as_ref()),
                        sel!(stepped:),
                        UIControlEvents::ValueChanged,
                    )
                };
                cell.setAccessoryView(Some(&stepper));
                cell.setSelectionStyle(objc2_ui_kit::UITableViewCellSelectionStyle::None);
            }
        }
        if let (Some(dot), Some(image_view)) = (row.dot, cell.imageView()) {
            let image = UIImage::systemImageNamed(&NSString::from_str("circle.fill"));
            image_view.setImage(image.as_deref());
            let color = match dot {
                Dot::Up => UIColor::systemGreenColor(),
                Dot::Connecting => UIColor::systemOrangeColor(),
                Dot::Down => UIColor::systemGrayColor(),
            };
            // SAFETY: a system color for the image view, on the main thread.
            unsafe { image_view.setTintColor(Some(&color)) };
        }
        cell
    }

    /// A form's text field for row `at`: kept, so Save reads what's typed.
    fn field(&self, at: &NSIndexPath, placeholder: &str, text: &str) -> Retained<UITextField> {
        let i = at.row() as usize;
        let mut fields = self.ivars().fields.borrow_mut();
        if let Some(field) = fields.get(i) {
            return field.retain();
        }
        let field = UITextField::new(self.mtm());
        field.setPlaceholder(Some(&NSString::from_str(placeholder)));
        field.setText(Some(&NSString::from_str(text)));
        // A host or user name: nothing capitalized, corrected or spell-checked.
        set_trait(&field, sel!(setAutocapitalizationType:), 0);
        set_trait(&field, sel!(setAutocorrectionType:), 1);
        set_trait(&field, sel!(setSpellCheckingType:), 1);
        field.setClearButtonMode(UITextFieldViewMode::WhileEditing);
        if i == 3 {
            // UIKeyboardTypeNumberPad.
            set_trait(&field, sel!(setKeyboardType:), 4);
        }
        while fields.len() < i {
            fields.push(UITextField::new(self.mtm()));
        }
        fields.push(field.retain());
        field
    }

    fn push(&self, page: Page) {
        let next = Page_::new(self.mtm(), page);
        if let Some(nav) = self.navigationController() {
            nav.pushViewController_animated(&next, true);
        }
    }

    fn perform(&self, act: Act) {
        match act {
            Act::OpenFont => self.push(Page::Font),
            Act::OpenMachines => self.push(Page::Machines),
            Act::Add => self.push(Page::Form(None)),
            Act::Edit(name) => {
                let machine = super::with_host(|host| host.machine(&name)).flatten();
                if let Some(machine) = machine {
                    self.push(Page::Form(Some(machine)));
                }
            }
            Act::AddFontFiles => {
                super::with_host(|host| host.pick_fonts_from(self));
            }
            Act::Delete(name) => {
                let in_form = matches!(*self.ivars().page.borrow(), Page::Form(_));
                super::with_host(|host| host.delete_machine(&name));
                refresh();
                if in_form {
                    self.pop();
                }
            }
            act => {
                super::with_host(|host| host.settings_act(&act));
                refresh();
            }
        }
    }

    fn alert(&self, title: &str, message: &str) {
        let mtm = self.mtm();
        let alert = UIAlertController::alertControllerWithTitle_message_preferredStyle(
            Some(&NSString::from_str(title)),
            Some(&NSString::from_str(message)),
            UIAlertControllerStyle::Alert,
            mtm,
        );
        let ok = UIAlertAction::actionWithTitle_style_handler(
            Some(&NSString::from_str("OK")),
            UIAlertActionStyle::Default,
            None,
            mtm,
        );
        alert.addAction(&ok);
        self.presentViewController_animated_completion(&alert, true, None);
    }
}

/// Sets one of a text field's `UITextInputTraits` (an `NSInteger` property). UIKit answers these
/// through message forwarding, which objc2's checked `msg_send!` reports as a missing method in
/// debug builds, so this sends the message unchecked.
fn set_trait(field: &UITextField, setter: objc2::runtime::Sel, value: isize) {
    type Setter = unsafe extern "C-unwind" fn(*const AnyObject, objc2::runtime::Sel, isize);
    // SAFETY: `objc_msgSend` called with the setter's own signature (`- (void)setX:(NSInteger)`),
    // on a live text field, on the main thread.
    unsafe {
        let send: Setter =
            std::mem::transmute(objc2::ffi::objc_msgSend as unsafe extern "C-unwind" fn());
        send((field as *const UITextField).cast(), setter, value);
    }
}

/// [`refresh`], once the host is free: from inside the host's frame (a connection's news, a
/// switch to another machine), where the pages can't read the state yet.
pub fn refresh_soon() {
    dispatch2::DispatchQueue::main().exec_async(refresh);
}

/// Rebuilds every open page from the state (a change, a connection's news).
pub fn refresh() {
    let open: Vec<Retained<Page_>> = OPEN.with(|open| {
        let mut open = open.borrow_mut();
        open.retain(|w| w.load().is_some());
        open.iter().filter_map(Weak::load).collect()
    });
    for page in open {
        page.rebuild();
    }
}

/// Opens the settings over `over`: floating in the middle on iPad, full screen on iPhone, dark,
/// with `pages` pushed on the settings page at once (the Machines page, from the palette's
/// "Machines"; `HERDR_FRONTEND_IOS_OPEN` for screenshots).
pub fn open_at(over: &UIViewController, pad: bool, pages: &[Page]) {
    let mtm = over.mtm();
    let root = Page_::new(mtm, Page::Settings);
    let nav = UINavigationController::initWithRootViewController(
        UINavigationController::alloc(mtm),
        &root,
    );
    nav.setModalPresentationStyle(if pad {
        UIModalPresentationStyle::FormSheet
    } else {
        UIModalPresentationStyle::FullScreen
    });
    nav.setOverrideUserInterfaceStyle(UIUserInterfaceStyle::Dark);
    for page in pages {
        nav.pushViewController_animated(&Page_::new(mtm, page.clone()), false);
    }
    over.presentViewController_animated_completion(&nav, true, None);
}

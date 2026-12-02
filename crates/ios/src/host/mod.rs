//! The UIKit host: the app delegate, one window scene, and the Metal view the app's Rune runtime
//! draws into (`docs/ios.md` "The host").
//!
//! UIKit calls in on the main thread only. The runtime lives in [`HOST`], a main-thread slot that
//! the view and the scene delegate borrow for each call, never across one.

mod path;
mod send;
mod settings;
mod share;
mod trace;
mod ui;
mod view;

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use objc2::rc::{Allocated, Retained};
use objc2::runtime::AnyObject;
use objc2::{
    ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send,
};
use objc2_foundation::{NSDictionary, NSObject, NSObjectProtocol, NSSet, NSString};
use objc2_ui_kit::{
    UIApplication, UIApplicationDelegate, UIColor, UIOpenURLContext, UIResponder, UIScene,
    UISceneConnectionOptions, UISceneDelegate, UISceneSession, UIWindow, UIWindowScene,
    UIWindowSceneDelegate,
};

pub use view::Host;

thread_local! {
    /// The running app, once the scene connected: main thread only.
    static HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
}

/// Runs `f` with the host, if the scene has connected and nothing else holds it.
pub(crate) fn with_host<R>(f: impl FnOnce(&mut Host) -> R) -> Option<R> {
    HOST.with(|slot| {
        let mut slot = slot.try_borrow_mut().ok()?;
        slot.as_mut().map(f)
    })
}

/// Set while a wake is on its way to the main thread, so a burst of news sends one.
static WAKE_QUEUED: AtomicBool = AtomicBool::new(false);

/// The runtime's waker: from any thread, gets the main thread to draw a frame.
pub(crate) fn waker() -> rune::Waker {
    Arc::new(|| {
        if !WAKE_QUEUED.swap(true, Ordering::AcqRel) {
            dispatch2::DispatchQueue::main().exec_async(|| {
                WAKE_QUEUED.store(false, Ordering::Release);
                with_host(Host::wake);
            });
        }
    })
}

/// Starts UIKit with [`AppDelegate`]; never returns.
pub fn run() {
    let mtm = MainThreadMarker::new().expect("herdr-frontend-ios starts on the main thread");
    rune::embed::prewarm();
    // Classes `define_class!` makes are registered with the runtime on first use; UIKit looks
    // these two up by name (the delegate's, and the scene manifest's in Info.plist).
    let _ = (AppDelegate::class(), SceneDelegate::class());
    let delegate = NSString::from_str(AppDelegate::NAME);
    UIApplication::main(None, Some(&delegate), mtm);
}

define_class!(
    // SAFETY: `UIResponder` has no subclassing requirements, and `AppDelegate` has no `Drop`.
    #[unsafe(super(UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "HerdrAppDelegate"]
    struct AppDelegate;

    // SAFETY: `NSObjectProtocol` has no safety requirements.
    unsafe impl NSObjectProtocol for AppDelegate {}

    // SAFETY: each method has the selector's signature.
    unsafe impl UIApplicationDelegate for AppDelegate {
        #[unsafe(method(application:didFinishLaunchingWithOptions:))]
        fn did_finish_launching(
            &self,
            _app: &UIApplication,
            _options: Option<&NSDictionary<NSString, AnyObject>>,
        ) -> bool {
            true
        }
    }
);

/// The scene delegate's window, which it keeps.
#[derive(Default)]
struct SceneIvars {
    window: RefCell<Option<Retained<UIWindow>>>,
}

define_class!(
    // SAFETY: `UIResponder` has no subclassing requirements, and `SceneDelegate` has no `Drop`.
    #[unsafe(super(UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "HerdrSceneDelegate"]
    #[ivars = SceneIvars]
    struct SceneDelegate;

    impl SceneDelegate {
        /// UIKit makes the delegate the Info.plist's scene manifest names with `init`.
        #[unsafe(method_id(init))]
        fn init(this: Allocated<Self>) -> Retained<Self> {
            let this = this.set_ivars(SceneIvars::default());
            // SAFETY: `UIResponder`'s `init` has this signature.
            unsafe { msg_send![super(this), init] }
        }
    }

    // SAFETY: `NSObjectProtocol` has no safety requirements.
    unsafe impl NSObjectProtocol for SceneDelegate {}

    // SAFETY: each method has the selector's signature.
    unsafe impl UISceneDelegate for SceneDelegate {
        #[unsafe(method(scene:willConnectToSession:options:))]
        fn will_connect(
            &self,
            scene: &UIScene,
            _session: &UISceneSession,
            _options: &UISceneConnectionOptions,
        ) {
            let mtm = self.mtm();
            let Some(scene) = scene.downcast_ref::<UIWindowScene>() else {
                return;
            };
            let window = UIWindow::initWithWindowScene(UIWindow::alloc(mtm), scene);
            let controller = view::Controller::new(mtm);
            window.setBackgroundColor(Some(&UIColor::blackColor()));
            window.setRootViewController(Some(&controller));
            window.makeKeyAndVisible();
            *self.ivars().window.borrow_mut() = Some(window);
        }

        #[unsafe(method(sceneDidEnterBackground:))]
        fn did_enter_background(&self, _scene: &UIScene) {
            with_host(|host| host.background(true));
        }

        #[unsafe(method(sceneWillEnterForeground:))]
        fn will_enter_foreground(&self, _scene: &UIScene) {
            with_host(|host| host.background(false));
        }

        #[unsafe(method(sceneDidBecomeActive:))]
        fn did_become_active(&self, _scene: &UIScene) {
            with_host(|host| host.active(true));
        }

        #[unsafe(method(sceneWillResignActive:))]
        fn will_resign_active(&self, _scene: &UIScene) {
            with_host(|host| host.active(false));
        }

        #[unsafe(method(scene:openURLContexts:))]
        fn open_urls(&self, _scene: &UIScene, _contexts: &NSSet<UIOpenURLContext>) {}
    }

    // SAFETY: each method has the selector's signature.
    unsafe impl UIWindowSceneDelegate for SceneDelegate {
        #[unsafe(method_id(window))]
        fn window(&self) -> Option<Retained<UIWindow>> {
            self.ivars().window.borrow().clone()
        }

        #[unsafe(method(setWindow:))]
        fn set_window(&self, window: Option<&UIWindow>) {
            *self.ivars().window.borrow_mut() = window.map(|w| w.retain());
        }
    }
);

/// Installs the running app once the view has a layer to draw into, and starts following the
/// network for it.
pub(crate) fn install(host: Host) {
    HOST.with(|slot| *slot.borrow_mut() = Some(host));
    // The trace's clock starts with the host.
    trace::on();
    path::watch();
}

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
    static HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
}

pub(crate) fn with_host<R>(f: impl FnOnce(&mut Host) -> R) -> Option<R> {
    HOST.with(|slot| {
        let mut slot = slot.try_borrow_mut().ok()?;
        slot.as_mut().map(f)
    })
}

static WAKE_QUEUED: AtomicBool = AtomicBool::new(false);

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

pub fn run() {
    let mtm = MainThreadMarker::new().expect("herdr-frontend-ios starts on the main thread");
    rune::embed::prewarm();
    let _ = (AppDelegate::class(), SceneDelegate::class());
    let delegate = NSString::from_str(AppDelegate::NAME);
    UIApplication::main(None, Some(&delegate), mtm);
}

define_class!(
    #[unsafe(super(UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "HerdrAppDelegate"]
    struct AppDelegate;

    unsafe impl NSObjectProtocol for AppDelegate {}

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

#[derive(Default)]
struct SceneIvars {
    window: RefCell<Option<Retained<UIWindow>>>,
}

define_class!(
    #[unsafe(super(UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "HerdrSceneDelegate"]
    #[ivars = SceneIvars]
    struct SceneDelegate;

    impl SceneDelegate {
        #[unsafe(method_id(init))]
        fn init(this: Allocated<Self>) -> Retained<Self> {
            let this = this.set_ivars(SceneIvars::default());
            unsafe { msg_send![super(this), init] }
        }
    }

    unsafe impl NSObjectProtocol for SceneDelegate {}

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

pub(crate) fn install(host: Host) {
    HOST.with(|slot| *slot.borrow_mut() = Some(host));
    trace::on();
    path::watch();
}

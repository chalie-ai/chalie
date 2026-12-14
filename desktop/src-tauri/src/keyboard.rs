use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::NonNull;

use block2::RcBlock;
use objc2::define_class;
use objc2::msg_send;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_core_foundation::{CGFloat, CGRect};
use objc2_foundation::{
    ns_string, NSArray, NSDictionary, NSKeyValueChangeKey, NSKeyValueObservingOptions,
    NSNotification, NSNotificationCenter, NSNumber, NSObject,
    NSObjectNSKeyValueObserverRegistration, NSObjectProtocol, NSOperationQueue, NSString, NSValue,
};
use objc2_ui_kit::{
    NSLayoutConstraint, UIKeyboardAnimationDurationUserInfoKey, UIKeyboardFrameEndUserInfoKey,
    UIKeyboardWillChangeFrameNotification, UIKeyboardWillHideNotification, UIScrollView,
    UIScrollViewContentInsetAdjustmentBehavior, UIView,
};
use tauri::WebviewWindow;

thread_local! {
    static OBSERVERS: RefCell<Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>> =
        const { RefCell::new(Vec::new()) };
    static PAINTERS: RefCell<Vec<Retained<Painter>>> = const { RefCell::new(Vec::new()) };
}

pub(crate) fn follow(window: &WebviewWindow) {
    let problem = window.with_webview(|webview| unsafe { watch(webview.inner()) });
    if let Err(problem) = problem {
        log::warn!("the keyboard could not be watched from the webview: {problem}");
    }
}

unsafe fn watch(webview: *mut c_void) {
    let Some(main) = MainThreadMarker::new() else {
        log::warn!(
            "the webview was not inspected on the main thread, so the keyboard is not followed"
        );
        return;
    };
    let Some(native) = Retained::retain(webview.cast::<AnyObject>()) else {
        log::warn!("the webview had no native view to keep above the keyboard");
        return;
    };
    let Ok(view) = native.downcast::<UIView>() else {
        log::warn!(
            "the webview's native view was not a uikit view, so the keyboard is not followed"
        );
        return;
    };
    let Some(superview) = view.superview() else {
        log::warn!(
            "the webview's native view had no superview yet, so the keyboard is not followed"
        );
        return;
    };
    let scroll: *mut UIScrollView = msg_send![&*view, scrollView];
    let Some(scroll) = NonNull::new(scroll) else {
        log::warn!("the webview had no scroll view to stop adjusting for the keyboard");
        return;
    };
    scroll
        .as_ref()
        .setContentInsetAdjustmentBehavior(UIScrollViewContentInsetAdjustmentBehavior::Never);
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    let guide = superview.safeAreaLayoutGuide();
    let guide_top = guide.topAnchor();
    let view_top = view.topAnchor();
    let view_leading = view.leadingAnchor();
    let view_trailing = view.trailingAnchor();
    let view_bottom = view.bottomAnchor();
    let constraints = [
        view_top.constraintEqualToAnchor(&guide_top),
        view_leading.constraintEqualToAnchor(&superview.leadingAnchor()),
        view_trailing.constraintEqualToAnchor(&superview.trailingAnchor()),
        view_bottom.constraintEqualToAnchor(&superview.bottomAnchor()),
    ];
    let bottom = Weak::new(&*constraints[3]);
    NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&constraints), main);
    let center = NSNotificationCenter::defaultCenter();
    let queue = NSOperationQueue::mainQueue();
    let changed = center.addObserverForName_object_queue_usingBlock(
        Some(UIKeyboardWillChangeFrameNotification),
        None,
        Some(&queue),
        &observer(Weak::new(&view), bottom.clone(), main, false),
    );
    let hidden = center.addObserverForName_object_queue_usingBlock(
        Some(UIKeyboardWillHideNotification),
        None,
        Some(&queue),
        &observer(Weak::new(&view), bottom, main, true),
    );
    OBSERVERS.with(|held| held.borrow_mut().extend([changed, hidden]));
    let painter: Retained<Painter> = unsafe { msg_send![main.alloc::<Painter>(), init] };
    view.addObserver_forKeyPath_options_context(
        &painter,
        ns_string!("themeColor"),
        NSKeyValueObservingOptions::Initial | NSKeyValueObservingOptions::New,
        std::ptr::null_mut(),
    );
    PAINTERS.with(|held| held.borrow_mut().push(painter));
}

fn observer(
    view: Weak<UIView>,
    bottom: Weak<NSLayoutConstraint>,
    main: MainThreadMarker,
    hiding: bool,
) -> RcBlock<dyn Fn(NonNull<NSNotification>)> {
    RcBlock::new(move |notification: NonNull<NSNotification>| unsafe {
        let Some(view) = view.load() else {
            return;
        };
        fit(view, bottom.clone(), notification.as_ref(), main, hiding);
    })
}

unsafe fn fit(
    native: Retained<UIView>,
    bottom: Weak<NSLayoutConstraint>,
    notification: &NSNotification,
    main: MainThreadMarker,
    hiding: bool,
) {
    let Some(superview) = native.superview() else {
        log::warn!("the webview's native view had no superview to size itself against");
        return;
    };
    let Some(bottom) = bottom.load() else {
        return;
    };
    let covered = if hiding {
        0.0
    } else {
        covered_bottom(&superview, notification)
    };
    let bounds = superview.bounds();
    let covered = covered.max(0.0).min(bounds.size.height - 1.0);
    bottom.setConstant(-covered);
    let duration = animation_duration(notification);
    let superview_clone = Retained::clone(&superview);
    UIView::animateWithDuration_animations(
        duration,
        &RcBlock::new(move || superview_clone.layoutIfNeeded()),
        main,
    );
}

unsafe fn covered_bottom(superview: &UIView, notification: &NSNotification) -> CGFloat {
    let Some(frame) = keyboard_frame(superview, notification) else {
        return 0.0;
    };
    let bounds = superview.bounds();
    let bottom = bounds.origin.y + bounds.size.height;
    let across = frame.origin.x.max(bounds.origin.x)
        < (frame.origin.x + frame.size.width).min(bounds.origin.x + bounds.size.width);
    if !across || frame.origin.y + frame.size.height < bottom {
        return 0.0;
    }
    bottom - frame.origin.y.max(bounds.origin.y)
}

unsafe fn keyboard_frame(superview: &UIView, notification: &NSNotification) -> Option<CGRect> {
    let frame = notification
        .userInfo()?
        .objectForKey(UIKeyboardFrameEndUserInfoKey)?
        .downcast::<NSValue>()
        .ok()?
        .get_rect()?;
    Some(superview.convertRect_fromView(frame, None))
}

unsafe fn animation_duration(notification: &NSNotification) -> f64 {
    notification
        .userInfo()
        .and_then(|user_info| user_info.objectForKey(UIKeyboardAnimationDurationUserInfoKey))
        .and_then(|duration| duration.downcast::<NSNumber>().ok())
        .map(|duration| duration.as_f64())
        .unwrap_or(0.0)
}

define_class!(
    #[name = "ChalieUnderPagePainter"]
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    struct Painter;

    impl Painter {
        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn observe_value(
            &self,
            _key_path: Option<&NSString>,
            object: Option<&AnyObject>,
            _change: Option<&NSDictionary<NSKeyValueChangeKey, AnyObject>>,
            _context: *mut c_void,
        ) {
            let Some(view) = object.and_then(|object| object.downcast_ref::<UIView>()) else {
                return;
            };
            let Some(superview) = view.superview() else {
                return;
            };
            unsafe {
                let page: *mut AnyObject = msg_send![view, themeColor];
                if page.is_null() {
                    return;
                }
                let _: () = msg_send![&*superview, setBackgroundColor: page];
            }
        }
    }
);

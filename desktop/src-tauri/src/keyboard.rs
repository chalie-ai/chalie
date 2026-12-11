use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::NonNull;

use block2::RcBlock;
use objc2::msg_send;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::MainThreadMarker;
use objc2_core_foundation::{CGFloat, CGRect, CGSize};
use objc2_foundation::{
    NSNotification, NSNotificationCenter, NSNumber, NSObjectProtocol, NSOperationQueue, NSValue,
};
use objc2_ui_kit::{
    UIKeyboardAnimationDurationUserInfoKey, UIKeyboardFrameEndUserInfoKey,
    UIKeyboardWillChangeFrameNotification, UIKeyboardWillHideNotification, UIScrollView,
    UIScrollViewContentInsetAdjustmentBehavior, UIView,
};
use tauri::WebviewWindow;

thread_local! {
    static OBSERVERS: RefCell<Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>> =
        const { RefCell::new(Vec::new()) };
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
    if view.superview().is_none() {
        log::warn!(
            "the webview's native view had no superview yet, so the keyboard is not followed"
        );
        return;
    }
    let scroll: *mut UIScrollView = msg_send![&*view, scrollView];
    let Some(scroll) = NonNull::new(scroll) else {
        log::warn!("the webview had no scroll view to stop adjusting for the keyboard");
        return;
    };
    scroll
        .as_ref()
        .setContentInsetAdjustmentBehavior(UIScrollViewContentInsetAdjustmentBehavior::Never);
    let center = NSNotificationCenter::defaultCenter();
    let queue = NSOperationQueue::mainQueue();
    let changed = center.addObserverForName_object_queue_usingBlock(
        Some(UIKeyboardWillChangeFrameNotification),
        None,
        Some(&queue),
        &observer(Weak::new(&view), main, false),
    );
    let hidden = center.addObserverForName_object_queue_usingBlock(
        Some(UIKeyboardWillHideNotification),
        None,
        Some(&queue),
        &observer(Weak::new(&view), main, true),
    );
    OBSERVERS.with(|held| held.borrow_mut().extend([changed, hidden]));
}

fn observer(
    view: Weak<UIView>,
    main: MainThreadMarker,
    hiding: bool,
) -> RcBlock<dyn Fn(NonNull<NSNotification>)> {
    RcBlock::new(move |notification: NonNull<NSNotification>| unsafe {
        let Some(view) = view.load() else {
            return;
        };
        fit(view, notification.as_ref(), main, hiding);
    })
}

unsafe fn fit(
    native: Retained<UIView>,
    notification: &NSNotification,
    main: MainThreadMarker,
    hiding: bool,
) {
    let Some(superview) = native.superview() else {
        log::warn!("the webview's native view had no superview to size itself against");
        return;
    };
    let page: *mut AnyObject = msg_send![&*native, underPageBackgroundColor];
    let _: () = msg_send![&*superview, setBackgroundColor: page];
    let bounds = superview.bounds();
    let covered = if hiding {
        0.0
    } else {
        covered_bottom(&superview, notification)
    };
    let height = (bounds.size.height - covered)
        .max(1.0)
        .min(bounds.size.height);
    let frame = CGRect::new(bounds.origin, CGSize::new(bounds.size.width, height));
    let duration = animation_duration(notification);
    let resized = native.clone();
    UIView::animateWithDuration_animations(
        duration,
        &RcBlock::new(move || resized.setFrame(frame)),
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
